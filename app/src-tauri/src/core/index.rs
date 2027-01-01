//! The signed mod index (hz-index): which releases moderators approved, the hashes of their archives and files, and what
//! was revoked. Installs and updates take their facts from it; revoked releases are switched off and stay off.
//!
//! A build with no keys does without it, as before. A build that can verify it needs a verified copy: until one is cached,
//! installs from the catalog wait for it and no installed mod counts as reviewed (its code is warned about at launch). An
//! expired index (no refresh for its lifetime) pauses new installs and updates, never launches.
use super::dto::IndexStatus;
use super::revoked::revoked_text;
use super::time::iso_utc;
use super::{Backend, Res};
use crate::error::invalid;
use hz_apply::PlanMod;
use hz_index::{Index, IndexState, Release};
use hz_kernel::{AppError, ErrorCode};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

/// How often the index is fetched again while the app runs.
pub const REFRESH_EVERY_SECS: i64 = 60 * 60;
/// Before a modded launch the index is fetched again unless the cached copy is younger than this (the gateway serves it
/// with max-age 60). This is what makes an emergency revocation reach players at once: the next launch, minutes after the
/// moderator pressed the button, runs without the revoked mod.
pub const LAUNCH_FRESH_SECS: i64 = 60;

/// How often Sigstore's trusted root is refreshed through TUF (it also is when a signature fails to verify).
pub const TRUST_REFRESH_SECS: i64 = 60 * 60;
const TRUST_AT: &str = "sigstore.root.at";
/// The mods a revocation switched off, with the release it covered (ident to rev), so the player hears when it is lifted.
const REVOKED_OFF: &str = "index.revoked_off";

/// The endings of what Windows or Linux runs, installs or loads: the same list as in the index's checks and the gateway.
const CODE: [&str; 33] = [
    ".dll", ".asi", ".exe", ".com", ".scr", ".pif", ".bat", ".cmd", ".ps1", ".psm1", ".vbs", ".vbe",
    ".js", ".jse", ".wsf", ".wsh", ".hta", ".msi", ".msp", ".lnk", ".reg", ".jar", ".cpl", ".sys",
    ".py", ".pyw", ".so", ".sh", ".run", ".appimage", ".desktop", ".appx", ".msix",
];

/// Files the game, a loader, Windows or Linux can run, by name: the index workflow's list (a pack may hold them only as an
/// entry or the launch program). `libx.so.1` is a library too. These are hashed again before every launch.
pub(crate) fn is_native_code(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    CODE.iter().any(|ext| p.ends_with(ext))
        || p.rsplit_once(".so.").is_some_and(|(_, v)| !v.is_empty() && v.split('.').all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())))
}

/// Whether a file on disk is code: by its name, or because it starts like a Windows or Linux program whatever it is called
/// (a pack can place `data.bin` as `loader.exe`).
fn is_code_file(path: &Path) -> bool {
    if is_native_code(&path.to_string_lossy()) {
        return true;
    }
    let mut head = Vec::new();
    let read = std::fs::File::open(path).and_then(|f| std::io::Read::read_to_end(&mut std::io::Read::take(f, 4), &mut head));
    read.is_ok() && (head.starts_with(b"MZ") || head.starts_with(b"\x7fELF"))
}

/// The files of an unpacked pack that a launch hashes again even when their size and time are as they were, with the hash each
/// has now. Taken just after a full check found every file to be the reviewed one, so `pack.json` can be trusted here:
/// - `pack.json` itself, which says where every file goes and what is started;
/// - its entries and its launch program;
/// - a file placed under a name that runs (`data.bin` placed as `horizon/loader.exe`);
/// - a file that is code by its own name, or that starts like a program.
fn code_files<'a>(dir: &Path, files: impl Iterator<Item = &'a String>) -> BTreeMap<String, String> {
    let manifest: serde_json::Value = std::fs::read(dir.join("pack.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let mut runs = BTreeSet::from(["pack.json".to_owned()]);
    runs.extend(manifest["entry"].as_array().into_iter().flatten().filter_map(|e| e["file"].as_str()).map(str::to_owned));
    runs.extend(manifest["launch"]["exe"].as_str().map(str::to_owned));
    for rule in manifest["place"].as_array().into_iter().flatten() {
        // A file placed into a folder keeps its own name; only a rule for one file can give it another.
        if let (Some(src), Some(dest)) = (rule["src"].as_str(), rule["dest"].as_str())
            && !dest.ends_with('/')
            && is_native_code(dest)
        {
            runs.insert(src.trim_end_matches('/').to_owned());
        }
    }
    files
        .filter(|f| runs.contains(*f) || is_code_file(&dir.join(f)))
        .filter_map(|f| Some((f.clone(), hz_pack::hash::sha256_file(&dir.join(f)).ok()?)))
        .collect()
}

/// Whether an unpacked pack holds code. Remembered per copy, because every look at the Garage asks: a pack unpacked again has
/// a new `pack.json` time.
pub(crate) fn holds_code(dir: &Path) -> bool {
    type Known = std::collections::HashMap<(std::path::PathBuf, Option<std::time::SystemTime>), bool>;
    static KNOWN: std::sync::LazyLock<std::sync::Mutex<Known>> = std::sync::LazyLock::new(Default::default);
    let key = (dir.to_path_buf(), std::fs::metadata(dir.join("pack.json")).and_then(|m| m.modified()).ok());
    if let Some(known) = crate::core::lock(&KNOWN).get(&key) {
        return *known;
    }
    let mut files = Vec::new();
    walk_files(dir, dir, &mut files);
    let code = files.iter().any(|f| is_code_file(&dir.join(f)));
    crate::core::lock(&KNOWN).insert(key, code);
    code
}

/// Set when a launch was refused because a reviewed release's code changed: the Garage then offers Repair.
pub(crate) fn code_changed_key(ident: &str, rev: &str) -> String {
    format!("repair.code.{ident}@{rev}")
}

fn unreadable(ident: &str, why: &str) -> AppError {
    AppError::new(ErrorCode::Io, format!("The files of {ident} could not be checked, so the game was not started ({why}). Try again in a moment. If it happens again, look at what the security program on this PC has blocked."))
}

fn sha_key(ident: &str, rev: &str) -> String {
    format!("pack.sha.{ident}@{rev}")
}

/// Size and modification time (ms) of every file under `dir`, by relative path.
fn stat_files(dir: &Path) -> BTreeMap<String, (u64, i64)> {
    let mut files = Vec::new();
    walk_files(dir, dir, &mut files);
    files
        .into_iter()
        .filter_map(|rel| {
            let m = std::fs::metadata(dir.join(&rel)).ok()?;
            let ms = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64;
            Some((rel, (m.len(), ms)))
        })
        .collect()
}

fn walk_files(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk_files(root, &p, out);
        } else if let Ok(rel) = p.strip_prefix(root) {
            out.push(rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"));
        }
    }
}

impl Backend {
    pub(crate) fn index_cached(&self) -> Option<hz_index::CachedIndex> {
        if !self.deps.index_verifier.enabled() {
            return None;
        }
        self.index.load(&self.dirs.index, &self.deps.index_verifier, self.deps.clock.as_ref()).ok().flatten()
    }

    pub fn index_status(&self) -> IndexStatus {
        let enabled = self.deps.index_verifier.enabled();
        match self.index_cached() {
            None => IndexStatus { enabled, state: if enabled { "missing" } else { "off" }, seq: None, fetched_at: None },
            Some(c) => IndexStatus {
                enabled,
                state: match c.state {
                    IndexState::Fresh => "fresh",
                    IndexState::Stale => "stale",
                    IndexState::Expired => "expired",
                },
                seq: Some(c.index.seq),
                fetched_at: Some(iso_utc(c.fetched_at)),
            },
        }
    }

    /// Refreshes Sigstore's trusted root through TUF (or, offline, reads the last one fetched) and verifies keyless
    /// signatures with it from now on. Nothing to do when this build has no keyless signer (development and tests).
    pub(crate) fn trust_refresh(&self) -> Res<()> {
        let Some(current) = self.deps.index_verifier.keyless() else { return Ok(()) };
        let root = hz_index::trust::fetch(&self.dirs.sigstore, false).or_else(|online| hz_index::trust::fetch(&self.dirs.sigstore, true).map_err(|_| online))?;
        self.deps.index_verifier.set_keyless(hz_index::KeylessVerifier::from_root(&root, current.policy().clone())?);
        self.set_kv(TRUST_AT, &self.deps.clock.now_unix().to_string())?;
        Ok(())
    }

    fn trust_refresh_if_due(&self) {
        let at: i64 = self.kv(TRUST_AT).and_then(|s| s.parse().ok()).unwrap_or(0);
        if self.deps.clock.now_unix() - at >= TRUST_REFRESH_SECS {
            let _ = self.trust_refresh();
        }
    }

    /// Fetches the signed index. A bad signature or an older index is refused and the cached copy stays. Then revoked
    /// releases that are installed are switched off.
    pub fn index_refresh(&self) -> Res<IndexStatus> {
        if !self.deps.index_verifier.enabled() {
            return Ok(self.index_status());
        }
        self.trust_refresh_if_due();
        let raw = self.gateway_get_text("index")?;
        let store = || hz_index::store(&self.dirs.index, &raw, &self.deps.index_verifier, self.deps.clock.as_ref());
        match store() {
            // A signature that does not verify may be signed under a newer Sigstore root (a key rotation): refresh the
            // root once and try again, so an emergency revocation is not held up by a rotation.
            Err(e) if e.code == ErrorCode::Signature && self.deps.index_verifier.keyless().is_some() && self.trust_refresh().is_ok() => {
                store()?;
            }
            other => {
                other?;
            }
        }
        self.index.forget();
        let off = self.apply_revocations()?;
        self.tell_library_changed();
        if !off.is_empty() {
            self.notice("revoked", &self.switched_off_text(&off));
        }
        let back = self.lifted_revocations()?;
        if !back.is_empty() {
            let it = if back.len() == 1 { "it" } else { "them" };
            self.notice("unrevoked", &format!("HorizonMods lifted the revocation of {}: you can switch {it} on again in the Garage.", back.join(", ")));
        }
        Ok(self.index_status())
    }

    /// From the background loop: refresh when the cached copy is older than REFRESH_EVERY_SECS (or missing).
    pub(crate) fn index_refresh_if_due(&self) {
        if !self.deps.index_verifier.enabled() {
            return;
        }
        let due = self.index_cached().is_none_or(|c| self.deps.clock.now_unix() - c.fetched_at >= REFRESH_EVERY_SECS);
        if due {
            let _ = self.index_refresh();
        }
    }

    /// Before a modded launch: fetch the index unless it is under a minute old, and switch off what was revoked. Offline
    /// or a server error never blocks the launch (the cached index still applies).
    pub(crate) fn index_refresh_before_launch(&self) {
        self.index_refresh_unless_fresh();
    }

    /// Fetches the index unless the cached copy is under a minute old (the gateway serves it with max-age 60). Used
    /// before a launch, when a release is not in the cached copy, and when someone checks for updates: a release
    /// approved minutes ago must not wait for the hourly refresh. A failed fetch keeps the cached copy.
    pub(crate) fn index_refresh_unless_fresh(&self) {
        if !self.deps.index_verifier.enabled() {
            return;
        }
        let fresh = self.index_cached().is_some_and(|c| self.deps.clock.now_unix() - c.fetched_at < LAUNCH_FRESH_SECS);
        if !fresh {
            let _ = self.index_refresh();
        }
    }

    /// The index for installs and updates: None when it is not in use yet, an error when it expired.
    pub(crate) fn index_for_install(&self) -> Res<Option<Arc<Index>>> {
        match self.index_cached() {
            // The reviewed list is required once the app can verify it: with no copy yet, nothing is installed.
            None if self.deps.index_verifier.enabled() => {
                // Never fetched (first start, or every earlier fetch failed): one try now, then refuse.
                let _ = self.index_refresh();
                match self.index_cached() {
                    Some(c) if c.state != IndexState::Expired => Ok(Some(c.index)),
                    _ => Err(invalid("The list of reviewed mods has not been loaded yet. Connect to the internet and try again.")),
                }
            }
            None => Ok(None),
            // Fetched lately and still too old: the list itself was not renewed, which nobody can mend from this side.
            Some(c) if c.state == IndexState::Expired && self.deps.clock.now_unix() - c.fetched_at < 24 * 60 * 60 => Err(invalid(
                "HorizonMods has not renewed its list of reviewed mods, so new installs and updates are paused. This is on our side, not your connection. Installed mods keep working.",
            )),
            Some(c) if c.state == IndexState::Expired => Err(invalid(
                "The list of reviewed mods could not be refreshed for two weeks, so new installs and updates are paused. Connect to the internet and open the app again; installed mods keep working.",
            )),
            Some(c) => Ok(Some(c.index)),
        }
    }

    /// The reviewed release to install, when the index is in use. Revoked, withdrawn and unknown releases are refused.
    pub(crate) fn index_release(&self, ident: &str, rev: &str) -> Res<Option<Release>> {
        let Some(mut index) = self.index_for_install()? else { return Ok(None) };
        if index.find(ident, rev).is_none() {
            // Approved since the last refresh? The cached copy may simply be older than the release.
            self.index_refresh_unless_fresh();
            if let Some(fresh) = self.index_for_install()? {
                index = fresh;
            }
        }
        if index.is_revoked(ident, rev) {
            return Err(invalid(format!("{ident} {rev} {} and cannot be installed.", revoked_text(&self.revocation_reason(ident, rev).unwrap_or_default()))));
        }
        let r = index.find(ident, rev).ok_or_else(|| invalid(format!("{ident} {rev} is not in the list of reviewed releases yet. Try again in a few minutes.")))?;
        if r.withdrawn {
            return Err(invalid(format!("{ident} {rev} was withdrawn and is no longer offered.")));
        }
        Ok(Some(r.clone()))
    }

    /// The newest reviewed release of a mod on the release channel, when the index is in use.
    pub(crate) fn index_latest(&self, ident: &str) -> Res<Option<Release>> {
        let Some(index) = self.index_for_install()? else { return Ok(None) };
        if index.find_mod(ident).is_some() {
            return Ok(index.latest(ident, "release").cloned());
        }
        // A mod the cached copy does not know yet: fetch once, unless the copy is under a minute old.
        self.index_refresh_unless_fresh();
        Ok(self.index_for_install()?.and_then(|i| i.latest(ident, "release").cloned()))
    }

    /// Remembers the archive hash an installed release came from, to tell reviewed copies from others later.
    pub(crate) fn remember_pack_sha(&self, ident: &str, rev: &str, sha256: &str) {
        let _ = self.set_kv(&sha_key(ident, rev), &sha256.to_ascii_lowercase());
    }

    /// After staging a download: every file must be exactly the reviewed release's (no extra, none missing or changed).
    pub(crate) fn check_staged_against_index(&self, dir: &Path, release: &Release) -> Res<()> {
        match hz_index::check_release(dir, release)? {
            Ok(()) => Ok(()),
            Err(diff) => {
                let _ = std::fs::remove_dir_all(dir);
                // the archive was checked before it was unpacked, so a file that is not there any more was taken away here
                if let Some(hz_index::FileMismatch::Missing(gone)) = diff.iter().find(|d| matches!(d, hz_index::FileMismatch::Missing(_))) {
                    let name = gone.rsplit('/').next().unwrap_or(gone);
                    return Err(AppError::new(ErrorCode::Io, format!("{name} disappeared while the mod was being unpacked, so the mod was not installed. A security program on this PC has probably removed it: look at what it has blocked, then try again.")));
                }
                Err(AppError::new(ErrorCode::Unsafe, "The pack does not match the release moderators reviewed, so it was not installed.").with("files", format!("{diff:?}")))
            }
        }
    }

    /// An installed release that its creator or staff withdrew (and that is not revoked): Some(the newest version still
    /// offered, if any).
    pub(crate) fn withdrawn_state(&self, ident: &str, rev: &str) -> Option<Option<String>> {
        let c = self.index_cached()?;
        let r = c.index.find(ident, rev)?;
        if !r.withdrawn || c.index.is_revoked(ident, rev) {
            return None;
        }
        Some(c.index.latest(ident, "release").map(|l| l.rev.clone()))
    }

    /// Revoked releases among the installed ones, with the reason.
    pub(crate) fn revocation_reason(&self, ident: &str, rev: &str) -> Option<String> {
        let index = self.index_cached()?.index;
        let m = index.find_mod(ident)?;
        if let Some(r) = &m.revoked {
            return Some(r.reason.clone());
        }
        m.releases.iter().find(|r| r.rev == rev).and_then(|r| r.revoked.as_ref()).map(|r| r.reason.clone())
    }

    /// Switches off every mod whose installed release was revoked, in every loadout of every game: not only the active
    /// one, since at start the index is read before the game folder is found, and another loadout may hold the mod.
    /// Returns each mod switched off, once.
    pub(crate) fn apply_revocations(&self) -> Res<Vec<String>> {
        if self.index_cached().is_none() {
            return Ok(Vec::new());
        }
        let installed = self.installed_revs()?;
        let loadouts: Vec<i64> = {
            let v = self.vault();
            let mut ids = Vec::new();
            for g in v.games()? {
                ids.extend(v.loadouts(g.id)?.into_iter().map(|l| l.id));
            }
            ids
        };
        let mut off = std::collections::BTreeSet::new();
        let mut covered = std::collections::BTreeMap::new();
        for id in loadouts {
            let mut entries = self.vault().entries(id)?;
            let mut changed = false;
            for e in entries.iter_mut().filter(|e| e.enabled) {
                let Some(rev) = installed.get(&e.ident).and_then(|r| Self::effective_rev(e, r)) else { continue };
                if self.revocation_reason(&e.ident, &rev).is_some() {
                    e.enabled = false;
                    changed = true;
                    off.insert(e.ident.clone());
                    covered.insert(e.ident.clone(), rev);
                }
            }
            if changed {
                self.vault().set_entries(id, &entries)?;
                self.touch_loadout(id)?;
            }
        }
        if !covered.is_empty() {
            let mut known: std::collections::BTreeMap<String, String> = self.kv_json(REVOKED_OFF).unwrap_or_default();
            known.extend(covered);
            self.set_kv_json(REVOKED_OFF, &known)?;
        }
        Ok(off.into_iter().collect())
    }

    /// Mods a revocation switched off whose revocation has since been lifted (two admins overturned it), each named once.
    /// They stay off: the player decides whether to switch them on again. A mod removed since, or no longer holding the
    /// release that was revoked, is forgotten without a word.
    pub(crate) fn lifted_revocations(&self) -> Res<Vec<String>> {
        let mut known: std::collections::BTreeMap<String, String> = self.kv_json(REVOKED_OFF).unwrap_or_default();
        if known.is_empty() || self.index_cached().is_none() {
            return Ok(Vec::new());
        }
        let installed = self.installed_revs()?;
        let mut lifted = Vec::new();
        known.retain(|ident, rev| {
            if !installed.get(ident).is_some_and(|revs| revs.contains(rev)) {
                return false;
            }
            if self.revocation_reason(ident, rev).is_some() {
                return true;
            }
            lifted.push(ident.clone());
            false
        });
        self.set_kv_json(REVOKED_OFF, &known)?;
        Ok(lifted)
    }

    /// "reviewed", "unreviewed" or "unknown" (index not in use) for an installed release.
    pub(crate) fn review_state(&self, ident: &str, rev: &str) -> &'static str {
        let Some(c) = self.index_cached() else {
            // A build that can verify the list but has no verified copy yet can't vouch for anything.
            return if self.deps.index_verifier.enabled() { "unreviewed" } else { "unknown" };
        };
        let ours = self.kv(&sha_key(ident, rev));
        match (c.index.find(ident, rev), ours) {
            (Some(r), Some(sha)) if r.archive.sha256.eq_ignore_ascii_case(&sha) => "reviewed",
            _ => "unreviewed",
        }
    }

    /// Before a launch: revoked mods are refused, and the files of reviewed releases are checked against the signed
    /// index, so nothing changed on disk since install is deployed as reviewed. Files whose size and time are as they
    /// were at the last full check are not hashed again. Mods that are not reviewed releases are not checked here (the
    /// launch preview warns about their code).
    pub(crate) fn verify_before_launch(&self, mods: &[PlanMod]) -> Res<()> {
        for m in mods {
            if let Some(reason) = self.revocation_reason(&m.ident, &m.rev) {
                return Err(invalid(format!("{} {} {}. Switch it off in the Garage.", m.ident, m.rev, revoked_text(&reason))));
            }
            if let Some(path) = self.check_reviewed_files(&m.ident, &m.rev, false)? {
                let _ = self.set_kv(&code_changed_key(&m.ident, &m.rev), "1");
                return Err(AppError::new(ErrorCode::Unsafe, format!("{path} of {} is no longer the reviewed file. Press Repair on {} in the Garage before launching.", m.ident, m.ident)));
            }
        }
        Ok(())
    }

    /// For a reviewed release: the first file on disk that is not exactly the reviewed one (changed, added or missing),
    /// as the signed index lists them. A full check that passes records each file's size and time, and the hashes of the
    /// files that can run (`code_files`); later checks hash everything again only when a size or time changed, unless
    /// `deep` (Repair). An error when a file cannot be read: that says nothing about what is in it.
    fn check_reviewed_files(&self, ident: &str, rev: &str, deep: bool) -> Res<Option<String>> {
        let Some(c) = self.index_cached().filter(|_| self.review_state(ident, rev) == "reviewed") else { return Ok(None) };
        let Some(release) = c.index.find(ident, rev) else { return Ok(None) };
        let dir = self.staged_dir(ident, rev);
        let (key, code_key) = (format!("staged.stat.{ident}@{rev}"), format!("staged.code.{ident}@{rev}"));
        let now = stat_files(&dir);
        if !deep
            && self.kv_json::<BTreeMap<String, (u64, i64)>>(&key).is_some_and(|seen| seen == now)
            && let Some(code) = self.kv_json::<BTreeMap<String, String>>(&code_key)
        {
            // Whoever changes a file can set its size and time back: what can run is always hashed again, against the index
            // or, for a file it lists only within one hash, against the full check. So is any file that starts like a
            // program now, whatever it was then.
            for path in now.keys().filter(|p| code.contains_key(*p) || is_code_file(&dir.join(p))) {
                let want = release.files.iter().find(|f| &f.path == path).map(|f| f.sha256.as_str()).or_else(|| code.get(path).map(String::as_str));
                match hz_kernel::when_free(|| hz_pack::hash::sha256_file(&dir.join(path))) {
                    Ok(is) if want == Some(is.as_str()) => {}
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(unreadable(ident, &format!("{path}: {}", hz_kernel::io_message(&e)))),
                    _ => return Ok(Some(path.clone())),
                }
            }
            self.files_are_reviewed(ident, rev);
            return Ok(None);
        }
        match hz_index::check_release(&dir, release) {
            Ok(Ok(())) => {
                let _ = self.set_kv_json(&code_key, &code_files(&dir, now.keys()));
                let _ = self.set_kv_json(&key, &now);
                self.files_are_reviewed(ident, rev);
                Ok(None)
            }
            Ok(Err(diff)) => Ok(diff.first().map(|m| match m {
                hz_index::FileMismatch::Missing(p) | hz_index::FileMismatch::Extra(p) | hz_index::FileMismatch::Changed(p) => p.clone(),
                hz_index::FileMismatch::Unknown => "a file".to_owned(),
            })),
            Err(e) => Err(unreadable(ident, &e.message)),
        }
    }

    /// The same for Repair, which also brings back what cannot be read.
    pub(crate) fn changed_reviewed_files(&self, ident: &str, rev: &str, deep: bool) -> Option<String> {
        self.check_reviewed_files(ident, rev, deep).unwrap_or_else(|_| Some("a file".to_owned()))
    }

    /// A file that was changed or gone at an earlier launch is the reviewed one again: the Garage no longer offers Repair.
    fn files_are_reviewed(&self, ident: &str, rev: &str) {
        let key = code_changed_key(ident, rev);
        if self.kv(&key).as_deref() == Some("1") && self.set_kv(&key, "0").is_ok() {
            self.emit("library", &serde_json::Value::Null);
        }
    }

    /// Launch-preview warnings: switched-on mods with native code that moderators did not review. With no verified list
    /// loaded yet that is every mod with code; only a build that does without the list warns about none.
    pub(crate) fn unreviewed_code_warnings(&self, mods: &[PlanMod]) -> Vec<String> {
        if !self.deps.index_verifier.enabled() {
            return Vec::new();
        }
        mods.iter()
            .filter(|m| self.review_state(&m.ident, &m.rev) != "reviewed")
            .filter(|m| holds_code(&m.staged))
            .map(|m| format!("{} contains a DLL or program that HorizonMods moderators did not review. Only use it if you trust where it came from.", m.ident))
            .collect()
    }
}
