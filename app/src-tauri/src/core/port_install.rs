//! One-click install of a community port that publishes a ready-to-run `.exe`, or a portable `.zip` holding its launcher, in its latest release on GitHub, Codeberg (a port launcher like any other single-file program). The `.exe` is checked against the checksum GitHub shows
//! for it, or the checksum file the release carries; a release with neither is installed only when the person says so. That
//! check finds a damaged or swapped file, not a malicious author: the person confirms they trust the port first. HorizonMods
//! never starts the program while installing; it starts only when the person launches the game.
use super::api::ApiRequest;
use super::launcher::Launcher;
use super::ports::{segment_ok, Gpu};
use super::paths::write_atomic;
use super::{Backend, Res};
use crate::error::invalid;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::Ordering;

const MAX_DOWNLOAD: u64 = 1_000_000_000;
/// A portable archive may not unpack to more than this, or to more files than this (a zip bomb stops here).
const MAX_UNPACKED: u64 = 4_000_000_000;
const MAX_ENTRIES: usize = 20_000;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PortPlan {
    pub asset: String,
    pub size: u64,
    pub tag: String,
    /// A checksum for the file is known, so the download will be checked.
    pub verified: bool,
    /// The program is built from source by the port's own installer instead of downloaded as a file.
    pub source: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortInstalled {
    pub name: String,
    pub folder: String,
    pub tag: String,
    /// The installed program, now the launcher.
    pub launcher: Launcher,
    /// Something the person still has to do before the first start; empty when nothing.
    pub note: String,
}

#[derive(Debug, Clone)]
struct Repo {
    host: String,
    owner: String,
    name: String,
}

/// shortcut: GitHub and Forgejo-style hosts only; add others when they have a plain releases API.
fn parse_repo(url: &str) -> Option<Repo> {
    let t = url.trim();
    let rest = t.get(8..).filter(|_| t[..8].eq_ignore_ascii_case("https://"))?;
    let (host, path) = rest.split_once('/')?;
    let host = host.to_lowercase();
    if !matches!(host.as_str(), "github.com" | "codeberg.org") {
        return None;
    }
    let mut p = path.split(['/', '?', '#']);
    let owner = p.next().filter(|s| segment_ok(s))?;
    let name = p.next().map(|n| n.strip_suffix(".git").unwrap_or(n)).filter(|s| segment_ok(s))?;
    Some(Repo { host, owner: owner.to_owned(), name: name.to_owned() })
}

/// Whether Install can be tried for this repository address (the release may still have no `.exe`).
pub(crate) fn installable(url: &str) -> bool {
    parse_repo(url).is_some() || super::port_pengvin::is_pengvin(url)
}

fn releases_url(r: &Repo) -> String {
    if r.host == "github.com" {
        format!("https://api.github.com/repos/{}/{}/releases?per_page=10", r.owner, r.name)
    } else {
        format!("https://{}/api/v1/repos/{}/{}/releases?limit=10", r.host, r.owner, r.name)
    }
}

fn hex64(s: &str) -> Option<String> {
    (s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())).then(|| s.to_lowercase())
}

/// The sum listed for `name` in a checksum file (`hash  name` or `hash *name` per line).
fn listed_sum(file: &str, name: &str) -> Option<String> {
    file.lines().find_map(|l| {
        let (h, n) = l.trim().split_once(char::is_whitespace)?;
        (n.trim().trim_start_matches('*') == name).then(|| hex64(h)).flatten()
    })
}

/// The same; a file holding one bare hash is for its sibling.
pub(crate) fn sum_for(file: &str, name: &str) -> Option<String> {
    listed_sum(file, name).or_else(|| {
        let mut words = file.split_whitespace();
        let one = words.next().and_then(hex64);
        words.next().is_none().then_some(one).flatten()
    })
}

#[derive(Debug, Clone)]
struct Asset {
    name: String,
    size: u64,
    url: String,
    digest: Option<String>,
}

fn assets_of(release: &Value, host: &str) -> Vec<Asset> {
    release["assets"].as_array().map_or_else(Vec::new, |a| {
        a.iter()
            .filter_map(|x| {
                let url = x["browser_download_url"].as_str().filter(|u| u.starts_with(&format!("https://{host}/")))?.to_owned();
                let digest = x["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).and_then(hex64);
                Some(Asset { name: x["name"].as_str()?.to_owned(), size: x["size"].as_u64().unwrap_or(0), url, digest })
            })
            .collect()
    })
}

/// How well a release file fits this PC; `None` means not a candidate (not a program, an installer, or for another system or card).
fn score(a: &Asset, gpu: &Gpu) -> Option<i32> {
    let lower = a.name.to_lowercase();
    let zip = lower.ends_with(".zip");
    if !(lower.ends_with(".exe") || zip) || ["setup", "install", "uninstall", "update", "patch", "debug", "symbol", "crash"].iter().any(|w| lower.contains(w)) {
        return None;
    }
    let tokens: Vec<&str> = lower.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    let has = |set: &[&str]| tokens.iter().any(|t| set.contains(t));
    if has(&["linux", "macos", "mac", "darwin", "arm64", "aarch64"]) || (zip && has(&["src", "source", "sources", "symbols"])) {
        return None;
    }
    let (amd, nv, arc) = (has(&["amd", "radeon", "rdna"]), has(&["nvidia", "geforce"]), has(&["arc"]));
    if gpu.amd && !gpu.nvidia && (nv || arc) || gpu.nvidia && !gpu.amd && (amd || arc) {
        return None;
    }
    // a single program wins over an archive that has to be unpacked
    let mut s = if zip { -20 } else { 0 };
    if (gpu.amd && amd) || (gpu.nvidia && nv) {
        s += 10;
    }
    if lower.contains("launcher") {
        s += 3;
    }
    if has(&["windows", "win", "win64", "x64", "portable"]) {
        s += 2;
    }
    Some(s)
}

fn pick<'a>(assets: &'a [Asset], gpu: &Gpu) -> Option<&'a Asset> {
    // the better score wins; among equals the smaller download
    assets.iter().filter_map(|a| score(a, gpu).map(|s| (s, a))).max_by(|x, y| x.0.cmp(&y.0).then(y.1.size.cmp(&x.1.size))).map(|(_, a)| a)
}

/// The folder name for a release, from its tag: letters, digits and `._-` only, and never empty or dots alone. A tag of `..`
/// would put the port in the folder that holds every port, and the next reinstall would remove that whole folder.
fn tag_folder(tag: &str) -> Option<String> {
    let kept: String = tag.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')).take(60).collect();
    // Windows drops dots at the end of a folder name, so `v1.` and `v1` would be the same folder anyway
    let kept = kept.trim_end_matches('.');
    (!kept.is_empty()).then(|| kept.to_owned())
}

/// Names a checksum file might have.
fn looks_like_sums(a: &Asset) -> bool {
    let l = a.name.to_lowercase();
    (l.contains("sha256") || l.contains("checksum")) && !l.ends_with(".sig") && !l.ends_with(".asc") && !l.ends_with(".minisig")
}

/// The release file a checksum file is about by its name (`tool.exe.sha256` is about `tool.exe`); None for a list of all of them.
fn sums_about<'a>(sums: &Asset, assets: &'a [Asset]) -> Option<&'a str> {
    assets.iter().map(|a| a.name.as_str()).filter(|n| sums.name.strip_prefix(n).is_some_and(|rest| rest.starts_with('.'))).max_by_key(|n| n.len())
}

struct Found {
    repo: Repo,
    tag: String,
    asset: Asset,
    sum: Option<String>,
}

impl Backend {
    fn find_release(&self, url: &str) -> Res<Found> {
        let repo = parse_repo(url).ok_or_else(|| invalid("HorizonMods can install ports from GitHub and Codeberg only. Open the repository and install it yourself."))?;
        let body = self.deps.api.call(ApiRequest::get(releases_url(&repo)))?;
        let list: Value = serde_json::from_str(&body).map_err(|_| invalid("The host sent something unexpected."))?;
        let gpu = super::ports::host_gpu();
        for rel in list.as_array().map(Vec::as_slice).unwrap_or_default().iter().filter(|r| r["draft"].as_bool() != Some(true)) {
            let assets = assets_of(rel, &repo.host);
            let Some(asset) = pick(&assets, gpu) else { continue };
            if asset.size == 0 || asset.size > MAX_DOWNLOAD {
                continue;
            }
            let tag = tag_folder(rel["tag_name"].as_str().unwrap_or("release")).ok_or_else(|| invalid("The latest release of this port has a name HorizonMods cannot use as a folder. Open the repository and install it yourself."))?;
            let mut sum = asset.digest.clone();
            let mut sums: Vec<_> = assets.iter().filter(|s| looks_like_sums(s)).map(|s| (s, sums_about(s, &assets))).collect();
            // the file's own first, then lists, then what belongs to other files
            sums.sort_by_key(|(_, about)| about.map_or(1, |n| if n == asset.name { 0 } else { 2 }));
            for (s, about) in sums.into_iter().take(3) {
                if sum.is_some() {
                    break;
                }
                let mut text = String::new();
                if let Ok(mut r) = self.deps.http.get(&s.url, 0)
                    && r.status == 200
                    && r.body.by_ref().take(1_000_000).read_to_string(&mut text).is_ok()
                {
                    // a bare hash in another file's checksum file is not the hash of this one
                    sum = if about.is_none_or(|n| n == asset.name) { sum_for(&text, &asset.name) } else { listed_sum(&text, &asset.name) };
                }
            }
            return Ok(Found { repo, tag, asset: asset.clone(), sum });
        }
        Err(invalid("The latest releases of this port have no ready-to-run .exe or portable .zip for Windows and your graphics card. Open the repository and install it yourself."))
    }

    /// Two at once would unpack into the same folder, and one could throw away the only copy of the other's saves.
    pub(crate) fn one_port_at_a_time(&self) -> Res<std::sync::MutexGuard<'_, ()>> {
        match self.ports.try_lock() {
            Ok(one) => Ok(one),
            Err(std::sync::TryLockError::Poisoned(one)) => Ok(one.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => Err(invalid("Another port is being installed or removed. Wait until it is done, then try again.")),
        }
    }

    /// What Install would download, so the person can confirm it.
    pub fn ports_plan(&self, url: &str) -> Res<PortPlan> {
        if super::port_pengvin::is_pengvin(url) {
            return self.pengvin_plan();
        }
        let f = self.find_release(url)?;
        Ok(PortPlan { asset: f.asset.name, size: f.asset.size, tag: f.tag, verified: f.sum.is_some(), source: false })
    }

    /// Downloads the `.exe`, checks it, sets it as the launcher (it starts the game by itself) and follows the port's updates.
    /// Stops the port download or PengVIn build that is running. Once a downloaded file is being put in place, it is too late.
    pub fn ports_cancel(&self) {
        self.port_cancel.store(true, Ordering::SeqCst);
    }

    pub fn ports_install(&self, display: &str, url: &str, allow_unverified: bool) -> Res<PortInstalled> {
        let _one = self.one_port_at_a_time()?;
        self.port_cancel.store(false, Ordering::SeqCst);
        if super::port_pengvin::is_pengvin(url) {
            let done = self.pengvin_install()?;
            let _ = self.ports_follow(display, url);
            return Ok(done);
        }
        let f = self.find_release(url)?;
        if f.sum.is_none() && !allow_unverified {
            return Err(invalid("This release has no checksum, so the download cannot be checked. Confirm that you want to install it anyway."));
        }
        // the file name comes from the host: keep letters, digits and a few marks only
        let file_name: String = f.asset.name.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' }).collect();
        let base: PathBuf = self.dirs.root.join("ports").join(format!("{}__{}", f.repo.owner, f.repo.name));
        let target = base.join(&f.tag);
        std::fs::create_dir_all(&base)?;
        let part = base.join("download.part");
        let got = (|| -> Res<String> {
            let mut resp = self.deps.http.get(&f.asset.url, 0)?;
            // an error page is not the program
            if resp.status != 200 {
                return Err(hz_wire::WireError::Status(resp.status).into());
            }
            let mut file = std::fs::File::create(&part)?;
            let (mut h, mut buf, mut n) = (Sha256::new(), vec![0u8; 256 * 1024], 0u64);
            let mut told: Option<std::time::Instant> = None;
            loop {
                if self.port_cancel.load(Ordering::SeqCst) {
                    return Err(invalid("The download was stopped. Nothing was installed."));
                }
                let k = resp.body.read(&mut buf).map_err(|_| invalid("The connection broke off during the download, so nothing was installed. Try again."))?;
                if k == 0 {
                    break;
                }
                n += k as u64;
                if n > MAX_DOWNLOAD {
                    return Err(invalid("The download is larger than the allowed size."));
                }
                h.update(&buf[..k]);
                file.write_all(&buf[..k])?;
                if n >= f.asset.size || told.is_none_or(|t| t.elapsed().as_millis() >= 200) {
                    told = Some(std::time::Instant::now());
                    self.emit("portInstall", &serde_json::json!({ "done": n, "total": f.asset.size }));
                }
            }
            // a connection can end early and still look finished; without a checksum only the size says so
            if n != f.asset.size {
                return Err(invalid(format!("The download is not the whole file the release lists ({n} bytes instead of {}), so it was thrown away. Try again.", f.asset.size)));
            }
            Ok(hex::encode(h.finalize()))
        })();
        let got = match got {
            Ok(g) => g,
            Err(e) => {
                let _ = std::fs::remove_file(&part);
                return Err(e);
            }
        };
        if f.sum.as_ref().is_some_and(|w| *w != got) {
            let _ = std::fs::remove_file(&part);
            return Err(invalid("The download does not match the checksum the release lists, so it was thrown away."));
        }
        let in_use = || invalid("The installed port is in use. Close it and try again.");
        // a copy that is running right now cannot be replaced: say so, and leave it whole
        let exe = if file_name.to_lowercase().ends_with(".zip") {
            let staged = base.join("unpack.part");
            let _ = std::fs::remove_dir_all(&staged);
            let unpacked = unpack_zip(&part, &staged).and_then(|()| find_launcher(&staged, &f.repo.name));
            let _ = std::fs::remove_file(&part);
            let rel = match unpacked {
                Ok(rel) => rel,
                Err(e) => {
                    let _ = std::fs::remove_dir_all(&staged);
                    return Err(e);
                }
            };
            // set aside, not deleted: the clean-up below moves what was written in it into the new copy. A port that is
            // running cannot be renamed, so it stays whole.
            let previous = base.join(PREVIOUS);
            let set_aside = target.exists();
            if set_aside && (make_way(&previous).is_err() || std::fs::rename(&target, &previous).is_err()) {
                let _ = std::fs::remove_dir_all(&staged);
                return Err(in_use());
            }
            if let Err(e) = std::fs::rename(&staged, &target) {
                if set_aside {
                    let _ = std::fs::rename(&previous, &target);
                }
                let _ = std::fs::remove_dir_all(&staged);
                return Err(e.into());
            }
            target.join(rel)
        } else {
            std::fs::create_dir_all(&target)?;
            let exe = target.join(&file_name);
            let _ = std::fs::remove_file(&exe);
            if std::fs::rename(&part, &exe).is_err() {
                let _ = std::fs::remove_file(&part);
                return Err(in_use());
            }
            exe
        };
        // what the release brought, so that uninstalling can tell it from what the port and the person write later
        write_atomic(&base.join(SHIPPED), &serde_json::to_vec(&stamps(&base)?).map_err(|e| invalid(e.to_string()))?)?;
        let home = if super::port_store::shares_saves(url) { exe.parent().map(|p| p.display().to_string()).unwrap_or_default() } else { String::new() };
        let id = format!("{}-{}", f.repo.owner, f.repo.name);
        let used = self.port_list().into_iter().find(|p| p.id == id).map(|p| PathBuf::from(p.exe));
        self.register_port(super::port_store::InstalledPort {
            id,
            name: display.to_owned(),
            url: url.to_owned(),
            exe: exe.display().to_string(),
            args: String::new(),
            standalone: true,
            folder: base.display().to_string(),
            home,
            own_folder: false,
        })?;
        let launcher = self.launcher_get();
        // older installed releases of this port are no longer needed ("V1" and "v1" are one folder on Windows)
        for (n, old) in older_copies(&base, &f.tag, used.as_deref()).into_iter().enumerate() {
            super::port_store::strip_links(&old);
            // the first is the copy used last: its saves and settings win, and the others (left by updates that were cut off) only
            // fill gaps
            let moved = move_written(&old, &target, std::path::Path::new(""), &|rel, to| (n == 0 && is_users(rel)) || !to.exists());
            match moved.and_then(|_| Ok(n > 0 && holds_users(&old, std::path::Path::new(""))?)) {
                Ok(false) => {
                    let _ = std::fs::remove_dir_all(&old);
                }
                Ok(true) => self.notice("ports", &format!("An older copy of {display} holds other saves or settings than the newest one, so it is kept in {}.", old.display())),
                Err(err) => self.notice("ports", &format!("Some files of the older {display} could not be moved, so it is kept in {}: {err}", old.display())),
            }
        }
        // an installed port is followed from now on, so the start-up check can tell when it has a newer release
        let _ = self.ports_follow(display, url);
        Ok(PortInstalled { name: display.to_owned(), folder: target.display().to_string(), tag: f.tag, launcher, note: String::new() })
    }
}

/// The installed copy while a new one takes its place.
const PREVIOUS: &str = "previous.part";

/// Gives a set-aside copy that an earlier update left behind another name, so there is room for the next one. It may hold saves.
fn make_way(previous: &std::path::Path) -> std::io::Result<()> {
    if !previous.exists() {
        return Ok(());
    }
    let free = (1..1000).map(|n| previous.with_file_name(format!("previous-{n}.part"))).find(|p| !p.exists());
    std::fs::rename(previous, free.ok_or(std::io::ErrorKind::AlreadyExists)?)
}

/// The other copies of a port in its folder, the one used last first: the folder of the program that was in use (`used`), or
/// the copy just set aside when that was this release.
fn older_copies(base: &std::path::Path, tag: &str, used: Option<&std::path::Path>) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(base).into_iter().flatten().flatten().filter(|e| e.path().is_dir() && !e.file_name().eq_ignore_ascii_case(tag)).map(|e| e.path()).collect();
    all.sort_by_key(|p| (!used.is_some_and(|u| u.starts_with(p)), p.file_name().is_none_or(|n| n != PREVIOUS), std::cmp::Reverse(p.clone())));
    all
}

/// Whether files a person or the port changes are left in a copy.
fn holds_users(root: &std::path::Path, rel: &std::path::Path) -> std::io::Result<bool> {
    for e in std::fs::read_dir(root.join(rel))? {
        let e = e?;
        let (rel, kind) = (rel.join(e.file_name()), e.file_type()?);
        if (kind.is_dir() && holds_users(root, &rel)?) || (kind.is_file() && is_users(&rel) && !is_program(&rel)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether a file that both releases have is one a person or the port changes, so the old one is kept.
fn is_users(rel: &std::path::Path) -> bool {
    let ext = rel.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    matches!(ext.as_str(), "ini" | "cfg" | "toml" | "sav")
        || rel.components().any(|c| matches!(c.as_os_str().to_str(), Some(n) if n.eq_ignore_ascii_case("saves") || n.eq_ignore_ascii_case("save")))
}

fn is_program(rel: &std::path::Path) -> bool {
    rel.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe") || x.eq_ignore_ascii_case("dll"))
}

/// What larp and its forks write in their package; it goes from one version to the next whole.
const KEPT: [&str; 9] = ["data", "cache", "logs", "options.ini", "game-dir.txt", "bindings.ini", "bin/dlss", "bin/streamline", "bin/fsr"];

/// One of those, or saves that were set aside in the package when it began to use the shared ones (`port_store`).
fn is_kept(rel: &std::path::Path) -> bool {
    KEPT.iter().any(|k| rel.starts_with(k)) || rel.to_string_lossy().starts_with("data.hz-before-")
}

/// Takes the new package's own copy of what the old one kept out of the way.
fn clear_kept(old: &std::path::Path, new: &std::path::Path) -> std::io::Result<()> {
    for keep in KEPT.iter().filter(|k| old.join(k).exists()) {
        let new = new.join(keep);
        if new.is_dir() {
            std::fs::remove_dir_all(&new)?;
        } else if new.exists() {
            std::fs::remove_file(&new)?;
        }
    }
    Ok(())
}

/// Puts the files of `old` that `wanted` picks into `new` too. `old` is only read, so this can stop anywhere without a loss. A
/// file gets a second name where the disk allows it, as caches can be many gigabytes, and is copied elsewhere. Links are not followed.
fn share_written(old: &std::path::Path, new: &std::path::Path, rel: &std::path::Path, wanted: &dyn Fn(&std::path::Path, &std::path::Path) -> bool) -> std::io::Result<()> {
    for e in std::fs::read_dir(old.join(rel))? {
        let e = e?;
        let (rel, kind) = (rel.join(e.file_name()), e.file_type()?);
        let to = new.join(&rel);
        if kind.is_dir() {
            share_written(old, new, &rel, wanted)?;
        } else if kind.is_file() && wanted(&rel, &to) {
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent)?;
            }
            if to.exists() {
                std::fs::remove_file(&to)?;
            }
            if std::fs::hard_link(e.path(), &to).is_err() {
                std::fs::copy(e.path(), &to)?;
            }
        }
    }
    Ok(())
}

/// Moves what was written in a port's folder (saves, settings, screenshots) to `new`, for the files `wanted` picks, and says
/// how many. Program files stay behind. Links are not followed.
/// shortcut: on update, told apart by name; a port that keeps edited settings in another kind of file gets the new release's copy.
pub(super) fn move_written(old: &std::path::Path, new: &std::path::Path, rel: &std::path::Path, wanted: &dyn Fn(&std::path::Path, &std::path::Path) -> bool) -> std::io::Result<usize> {
    let mut moved = 0;
    for e in std::fs::read_dir(old.join(rel))? {
        let e = e?;
        let (rel, kind) = (rel.join(e.file_name()), e.file_type()?);
        if kind.is_dir() {
            moved += move_written(old, new, &rel, wanted)?;
        } else if kind.is_file() {
            let to = new.join(&rel);
            if !is_program(&rel) && wanted(&rel, &to) {
                if let Some(parent) = to.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::rename(e.path(), to)?;
                moved += 1;
            }
        }
    }
    Ok(moved)
}

/// The list of what a release brought, in the port's folder.
pub(super) const SHIPPED: &str = "shipped.json";
pub(super) type Stamps = std::collections::BTreeMap<String, (u64, u128)>;

/// Size and time of a file: enough to tell that nobody has written to it since.
pub(super) fn stamp(path: &std::path::Path) -> Option<(u64, u128)> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.len(), m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos()))
}

fn stamps(root: &std::path::Path) -> std::io::Result<Stamps> {
    fn walk(root: &std::path::Path, rel: &std::path::Path, out: &mut Stamps) -> std::io::Result<()> {
        for e in std::fs::read_dir(root.join(rel))? {
            let e = e?;
            let (rel, kind) = (rel.join(e.file_name()), e.file_type()?);
            if kind.is_dir() {
                walk(root, &rel, out)?;
            } else if let Some(s) = stamp(&e.path()).filter(|_| kind.is_file()) {
                out.insert(rel.to_string_lossy().into_owned(), s);
            }
        }
        Ok(())
    }
    let mut out = Stamps::new();
    walk(root, std::path::Path::new(""), &mut out)?;
    out.remove(SHIPPED);
    Ok(out)
}

/// Windows PowerShell, and the arguments that make it run this script.
pub(crate) fn powershell(script: &std::path::Path) -> (PathBuf, String) {
    let shell = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default()).join("System32/WindowsPowerShell/v1.0/powershell.exe");
    (shell, format!("-NoProfile -ExecutionPolicy Bypass -File \"{}\"", script.display()))
}

/// The larp package: `bin\\larp.exe` with `bin\\launch.ps1`, which reads `options.ini` and starts the game. Returns the program and
/// arguments that run it.
fn larp_command(folder: &std::path::Path) -> Res<(PathBuf, String)> {
    let script = folder.join("bin").join("launch.ps1");
    if !folder.join("bin").join("larp.exe").is_file() || !script.is_file() {
        return Err(invalid("This is not the folder of a core: it has no horizon-core.json, and no bin\\larp.exe and bin\\launch.ps1 as larp and its forks do. Choose the top folder of the package. If the port starts with a program of its own, you can choose that program as the launcher in Settings instead."));
    }
    if cfg!(not(windows)) {
        return Err(invalid("This port starts through Windows PowerShell, so it runs on Windows only."));
    }
    Ok(powershell(&script))
}

/// The folder inside an unpacked archive that holds the package: the top, or the one folder below it.
fn find_package(root: &std::path::Path) -> Res<PathBuf> {
    let has = |d: &std::path::Path| d.join(super::core_api::FILE).is_file() || d.join("bin").join("larp.exe").is_file();
    if has(root) {
        return Ok(PathBuf::new());
    }
    std::fs::read_dir(root).into_iter().flatten().flatten().find(|e| has(&e.path())).map(|e| PathBuf::from(e.file_name())).ok_or_else(|| invalid("This archive holds no core: it has no horizon-core.json and no bin\\larp.exe."))
}

impl Backend {
    /// Uses a core the person already has, as an unpacked folder or as the .zip it came in: any package with a `horizon-core.json`,
    /// or larp and its forks without one. A folder is started in place, so its settings, saves and cache stay there; a .zip is
    /// unpacked into the app's ports folder, keeping what an older copy had written. `display` names a package that does not name
    /// itself.
    pub fn ports_use_folder(&self, display: &str, folder: &str) -> Res<PortInstalled> {
        let _one = self.one_port_at_a_time()?;
        let given = std::path::Path::new(folder.trim());
        if !given.is_absolute() {
            return Err(invalid("Choose the folder or the .zip of the port."));
        }
        let unpacked;
        let dir: &std::path::Path = if given.is_file() && given.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) {
            let ports = self.dirs.root.join("ports");
            let staged = ports.join("unpack.part");
            let _ = std::fs::remove_dir_all(&staged);
            // read before anything of an older copy is touched, so a bad package changes nothing
            let (rel, id) = unpack_zip(given, &staged)
                .and_then(|()| find_package(&staged))
                .and_then(|rel| {
                    let core = super::core_api::read(&staged.join(&rel))?;
                    if core.is_none() {
                        larp_command(&staged.join(&rel))?; // refused before an older copy is touched
                    }
                    Ok((rel, core.map_or_else(|| "larp".to_owned(), |c| c.id)))
                })
                .inspect_err(|_| {
                    let _ = std::fs::remove_dir_all(&staged);
                })?;
            let fresh = staged.join(&rel);
            let base = ports.join(&id);
            let live = base.join("current");
            std::fs::create_dir_all(&base)?;
            // what this package brings and what the older one brought, to tell both from what is written later
            let inside = |rel: &str| std::path::Path::new("current").join(rel).to_string_lossy().into_owned();
            let ships: Stamps = stamps(&fresh)?.into_iter().map(|(rel, s)| (inside(&rel), s)).collect();
            let shipped: Option<Stamps> = std::fs::read(base.join(SHIPPED)).ok().and_then(|b| serde_json::from_slice(&b).ok());
            let previous = base.join(PREVIOUS);
            if live.exists() {
                // left from an update that finished: all that was written in it is in the current copy
                super::port_store::strip_links(&previous);
                let _ = std::fs::remove_dir_all(&previous);
            } else if previous.is_dir() {
                std::fs::rename(&previous, &live)?; // an update was cut off before the new copy was in place
            }
            if live.is_dir() {
                // what the old copy wrote (saves, shader cache, settings, downloaded libraries) goes into the new one as well; the
                // package's own files are replaced. The old copy stays whole until the new one stands in its place.
                let shared = clear_kept(&live, &fresh).and_then(|()| {
                    share_written(&live, &fresh, std::path::Path::new(""), &|rel, to| {
                        if is_kept(rel) {
                            return true;
                        }
                        let written = shipped.as_ref().is_none_or(|s| s.get(&inside(&rel.to_string_lossy())) != stamp(&live.join(rel)).as_ref());
                        !is_program(rel) && written && (is_users(rel) || (shipped.is_some() && !to.exists()))
                    })
                });
                if let Err(e) = shared {
                    let _ = std::fs::remove_dir_all(&staged);
                    return Err(invalid(format!("Your saves and settings could not be taken over, so nothing was changed: {}", hz_kernel::io_message(&e))));
                }
                if std::fs::rename(&live, &previous).is_err() {
                    let _ = std::fs::remove_dir_all(&staged);
                    return Err(invalid("The installed copy is in use. Close it and try again."));
                }
            }
            if let Err(e) = std::fs::rename(&fresh, &live) {
                let _ = std::fs::rename(&previous, &live);
                let _ = std::fs::remove_dir_all(&staged);
                return Err(e.into());
            }
            super::port_store::strip_links(&previous); // a linked `data` or `cache` is linked again when the port is registered
            let _ = std::fs::remove_dir_all(&previous);
            write_atomic(&base.join(SHIPPED), &serde_json::to_vec(&ships).map_err(|e| invalid(e.to_string()))?)?;
            let _ = std::fs::remove_dir_all(&staged);
            unpacked = live;
            &unpacked
        } else if given.is_dir() {
            given
        } else {
            return Err(invalid("Choose the folder or the .zip of the port."));
        };
        let core = super::core_api::read(dir)?;
        let (exe, args) = core.as_ref().map_or_else(|| larp_command(dir), super::core_api::Core::command)?;
        let zipped = given.is_file();
        if let Some(core) = core.as_ref().filter(|_| zipped) {
            // an archive made on Windows does not say which files are programs
            for program in [Some(&core.engine), core.start.as_ref().map(|(p, _)| p)].into_iter().flatten() {
                make_runnable(program)?;
            }
        }
        let id = core.as_ref().map_or_else(|| "larp".to_owned(), |c| c.id.clone());
        let name = core.as_ref().map_or_else(|| if display.trim().is_empty() { "larp".to_owned() } else { display.to_owned() }, |c| c.name.clone());
        // larp's family keeps its saves in `data` in the package, which its ports share; where another core keeps its own is its affair
        let larp = core.as_ref().is_none_or(|c| c.family == "larp");
        self.register_port(super::port_store::InstalledPort {
            id: id.clone(),
            name: name.clone(),
            url: String::new(),
            exe: exe.display().to_string(),
            args,
            standalone: true,
            folder: if zipped { self.dirs.root.join("ports").join(&id).display().to_string() } else { String::new() },
            home: if larp { dir.display().to_string() } else { String::new() },
            own_folder: !zipped,
        })?;
        let launcher = self.launcher_get();
        // started with its own launcher or script, the package has to know the game's folder; an engine is told it in the request
        let note = if larp && core.as_ref().is_none_or(|c| c.start.is_some()) { super::cnf::game_dir_note(dir) } else { String::new() };
        let tag = core.map(|c| c.version).filter(|v| !v.is_empty()).unwrap_or_else(|| "local".into());
        Ok(PortInstalled { name, folder: dir.display().to_string(), tag, launcher, note })
    }
}

/// Lets a program be started; Windows needs nothing for that.
pub(crate) fn make_runnable(path: &std::path::Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(path)?.permissions().mode();
        if mode & 0o100 == 0 {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode | 0o755))?;
        }
    }
    let _ = path;
    Ok(())
}

/// Unpacks a portable archive into `dest`. Every name must stay inside `dest`; links, drive letters and stream names are refused.
fn unpack_zip(zip_path: &std::path::Path, dest: &std::path::Path) -> Res<()> {
    unpack_zip_within(zip_path, dest, MAX_UNPACKED, MAX_ENTRIES)
}

/// The same, with the caller's own limits: saves are far smaller than a port.
pub(crate) fn unpack_zip_within(zip_path: &std::path::Path, dest: &std::path::Path, max_bytes: u64, max_entries: usize) -> Res<()> {
    let bad = |_| invalid("The downloaded archive is damaged.");
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(std::fs::File::open(zip_path)?)).map_err(bad)?;
    if zip.len() > max_entries {
        return Err(invalid("The archive holds too many files."));
    }
    std::fs::create_dir_all(dest)?;
    let mut left = max_bytes;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(bad)?;
        let rel = entry.enclosed_name().filter(|p| p.components().all(|c| matches!(c, std::path::Component::Normal(n) if !n.to_string_lossy().contains(':')))).ok_or_else(|| invalid("The archive holds a file with an unsafe name."))?;
        if rel.components().any(|c| hz_pack::is_windows_unsafe_segment(&c.as_os_str().to_string_lossy())) {
            return Err(invalid("The archive holds a file with an unsafe name."));
        }
        if entry.unix_mode().is_some_and(|m| m & 0o170_000 == 0o120_000) {
            return Err(invalid("The archive holds a link, which is not allowed."));
        }
        let out = dest.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut file = std::fs::File::create(&out)?;
        let n = std::io::copy(&mut (&mut entry).take(left + 1), &mut file)?;
        if n > left {
            return Err(invalid("The archive unpacks to more than the allowed size."));
        }
        left -= n;
        if entry.unix_mode().is_some_and(|m| m & 0o111 != 0) {
            make_runnable(&out)?;
        }
    }
    Ok(())
}

/// Where a copy of this port that the person installed themselves is likely to be: the program named like the repository, a few
/// folders down from the places people keep programs. The app's own ports folder is skipped.
pub(crate) fn find_existing(repo: &str, skip: &std::path::Path) -> Option<PathBuf> {
    let want = format!("{}.exe", repo.to_lowercase());
    // Installers put a program in one of a few fixed places (for example AppData/Local/Programs/<name>). Look there first, so a
    // big Downloads or Documents folder cannot use up the search budget before it gets there.
    let spots: Vec<PathBuf> = ["LOCALAPPDATA", "ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(std::env::var_os).map(PathBuf::from).flat_map(|b| [b.join("Programs"), b]).collect();
    if let Some(found) = in_install_spots(&want, &spots) {
        return Some(found);
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from) {
        roots.extend(["Desktop", "Downloads", "Documents", "Games", "AppData/Local/Programs"].map(|d| home.join(d)));
        roots.push(home);
    }
    #[cfg(windows)]
    roots.extend(('C'..='H').map(|d| PathBuf::from(format!("{d}:\\"))).filter(|p| p.is_dir()));
    // each place gets its own budget
    roots.into_iter().find_map(|root| find_below(root, &want, skip, 40_000))
}

/// The program `want` (lower case) at most three folders below `root`; gives up after `budget` files and folders.
fn find_below(root: PathBuf, want: &str, skip: &std::path::Path, budget: usize) -> Option<PathBuf> {
    let mut seen = 0usize;
    let mut level = vec![root];
    for depth in 0..4 {
        let mut next = Vec::new();
        for dir in level {
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                seen += 1;
                if seen > budget {
                    return None;
                }
                let p = e.path();
                let name = e.file_name().to_string_lossy().to_lowercase();
                if name == want && p.is_file() {
                    return Some(p);
                }
                let skipped = name.starts_with('.') || name.starts_with('$') || matches!(name.as_str(), "windows" | "appdata" | "node_modules" | "target" | "program files" | "program files (x86)" | "programdata" | "steamapps");
                if depth < 3 && !skipped && p.is_dir() && !p.starts_with(skip) && std::fs::read_link(&p).is_err() {
                    next.push(p);
                }
            }
        }
        level = next;
    }
    None
}

/// The program `want` (lower case) in a folder directly inside one of `spots` that has the port's name in its own. Names are compared without case.
fn in_install_spots(want: &str, spots: &[PathBuf]) -> Option<PathBuf> {
    let has = |dir: &std::path::Path| std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).find(|p| p.is_file() && p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase() == want));
    let stem = want.trim_end_matches(".exe");
    for spot in spots {
        for e in std::fs::read_dir(spot).into_iter().flatten().flatten() {
            if let Some(p) = Some(e.path()).filter(|d| d.is_dir() && e.file_name().to_string_lossy().to_lowercase().contains(stem)).and_then(|d| has(&d)) {
                return Some(p);
            }
        }
    }
    None
}

impl Backend {
    /// The copy of this port the person already has on the PC, if one can be found. Nothing is started or changed.
    pub fn ports_detect(&self, url: &str) -> Option<String> {
        if super::port_pengvin::is_pengvin(url) {
            return super::port_pengvin::installed().map(|p| p.display().to_string());
        }
        let r = parse_repo(url)?;
        find_existing(&r.name, &self.dirs.root.join("ports")).map(|p| p.display().to_string())
    }

    /// Uses a copy of an installable port that the person installed themselves, in place: it keeps its own settings, shaders, pipelines and
    /// saves, HorizonMods does not move or delete anything there. `path` is the program or the folder that holds it.
    pub fn ports_use_existing(&self, display: &str, url: &str, path: &str) -> Res<PortInstalled> {
        let _one = self.one_port_at_a_time()?;
        if super::port_pengvin::is_pengvin(url) {
            return self.pengvin_use_installed(); // it is always in one place, so `path` says nothing new
        }
        let r = parse_repo(url).ok_or_else(|| invalid("HorizonMods does not know this port."))?;
        let given = std::path::Path::new(path.trim());
        if !given.is_absolute() {
            return Err(invalid("Choose the folder of the port, or its program."));
        }
        let exe = if given.is_file() && given.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
            given.to_path_buf()
        } else if given.is_dir() {
            given.join(find_launcher(given, &r.name)?)
        } else {
            return Err(invalid("Choose the folder of the port, or its program."));
        };
        self.register_port(super::port_store::InstalledPort {
            id: format!("{}-{}", r.owner, r.name),
            name: display.to_owned(),
            url: url.to_owned(),
            exe: exe.display().to_string(),
            args: String::new(),
            standalone: true,
            folder: String::new(),
            home: String::new(),
            own_folder: true,
        })?;
        let _ = self.ports_follow(display, url);
        let launcher = self.launcher_get();
        Ok(PortInstalled { name: display.to_owned(), folder: exe.parent().map(|p| p.display().to_string()).unwrap_or_default(), tag: "local".into(), launcher, note: String::new() })
    }
}

/// The program that starts the port, relative to `root`: an `.exe` at the top or one folder down. One called a launcher wins, then
/// the one named like the repository (often the engine the launcher starts), then the only one there is. Helper tools of the port are never picked by guesswork.
fn find_launcher(root: &std::path::Path, repo: &str) -> Res<PathBuf> {
    let key = |s: &str| s.to_lowercase().chars().filter(char::is_ascii_alphanumeric).collect::<String>();
    let mut found: Vec<(i32, PathBuf)> = Vec::new();
    let mut scan = |dir: &std::path::Path, rel: PathBuf, depth: i32| {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let lower = name.to_lowercase();
            if !e.path().is_file() || !lower.ends_with(".exe") || ["setup", "install", "uninstall", "update", "crash", "helper"].iter().any(|w| lower.contains(w)) {
                continue;
            }
            let stem = key(lower.trim_end_matches(".exe"));
            let rank = if stem == key(repo) { 100 } else if lower.contains("launcher") { 120 } else { 0 };
            found.push((rank - depth * 10, rel.join(&name)));
        }
    };
    scan(root, PathBuf::new(), 0);
    for e in std::fs::read_dir(root).into_iter().flatten().flatten().filter(|e| e.path().is_dir()) {
        scan(&e.path(), PathBuf::from(e.file_name()), 1);
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    match found.as_slice() {
        [] => Err(invalid("The archive has no program to start. Open the repository and install it yourself.")),
        [(_, p)] => Ok(p.clone()),
        [(a, p), (b, _), ..] if a > b && *a >= 50 - 10 => Ok(p.clone()),
        _ => Err(invalid("The archive has several programs and it is not clear which one starts the port. Open the repository and install it yourself.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(name: &str, size: u64) -> Asset {
        Asset { name: name.into(), size, url: format!("https://github.com/a/b/releases/download/v1/{name}"), digest: None }
    }
    fn gpu(amd: bool, nvidia: bool) -> Gpu {
        Gpu { amd, nvidia, names: vec![] }
    }

    #[test]
    fn an_installed_program_is_found_in_its_install_folder_whatever_the_case() {
        let dir = std::env::temp_dir().join(format!("hz-spot-{}", std::process::id()));
        let app = dir.join("Programs").join("Sample");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::write(app.join("Sample.exe"), b"x").unwrap();
        std::fs::write(app.join("sample-cli.exe"), b"x").unwrap();
        assert_eq!(in_install_spots("sample.exe", &[dir.join("Programs")]), Some(app.join("Sample.exe")));
        assert_eq!(in_install_spots("larp.exe", &[dir.join("Programs")]), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_launcher_beats_the_runtime_that_shares_the_port_name() {
        let d = std::env::temp_dir().join(format!("hz-launch-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for n in ["sample.exe", "sample-launcher.exe", "sample-cli.exe"] {
            std::fs::write(d.join(n), b"x").unwrap();
        }
        assert_eq!(find_launcher(&d, "sample").unwrap(), PathBuf::from("sample-launcher.exe"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_release_tag_never_names_the_folder_above_it() {
        assert_eq!(tag_folder("v1.2.0").as_deref(), Some("v1.2.0"));
        assert_eq!(tag_folder("release 7/beta").as_deref(), Some("release7beta"));
        assert_eq!(tag_folder("v2.").as_deref(), Some("v2"));
        for bad in ["", ".", "..", "...", "/../", "..\\..", " . / . ", "💥"] {
            assert_eq!(tag_folder(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_sum_is_read_for_the_named_file_only() {
        let h = "a".repeat(64);
        let k = "b".repeat(64);
        let file = format!("{h}  one.exe\n{k} *two.exe\nnot a line\n");
        assert_eq!(sum_for(&file, "one.exe").unwrap(), h);
        assert_eq!(sum_for(&file, "two.exe").unwrap(), k);
        assert!(sum_for(&file, "three.exe").is_none());
        assert!(sum_for("zz  one.exe", "one.exe").is_none());
        // a file holding a single bare hash belongs to the file it sits next to
        assert_eq!(sum_for(&format!("{h}\n"), "x.exe").unwrap(), h);
        assert!(sum_for(&format!("{h}\n{k}\n"), "x.exe").is_none());
    }

    #[test]
    fn a_checksum_file_is_told_from_one_that_belongs_to_another_file() {
        let all = [asset("port.exe", 1), asset("tool.exe", 1), asset("port.exe.sha256", 1), asset("tool.exe.sha256", 1), asset("SHA256SUMS.txt", 1)];
        assert_eq!([&all[2], &all[3], &all[4]].map(|s| sums_about(s, &all)), [Some("port.exe"), Some("tool.exe"), None]);
    }

    #[test]
    fn a_big_folder_ends_the_search_in_that_place_only() {
        let d = tempfile::tempdir().unwrap();
        let deep = d.path().join("a/b");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("Port.exe"), b"x").unwrap();
        let look = |budget| find_below(d.path().to_path_buf(), "port.exe", std::path::Path::new("/none"), budget);
        assert_eq!((look(3), look(2)), (Some(deep.join("Port.exe")), None));
    }

    #[test]
    fn the_copy_used_last_comes_first() {
        let d = tempfile::tempdir().unwrap();
        for n in ["v1", "v2", "v3", "previous.part", "previous-1.part"] {
            std::fs::create_dir(d.path().join(n)).unwrap();
        }
        let first = |used: Option<&str>| older_copies(d.path(), "V3", used.map(|u| d.path().join(u)).as_deref()).first().and_then(|p| p.file_name()?.to_str().map(str::to_owned)).unwrap();
        assert_eq!((first(Some("v1/Port.exe")), first(Some("v3/Port.exe")), first(None)), ("v1".into(), "previous.part".into(), "previous.part".into()));
        assert_eq!(older_copies(d.path(), "V3", None).len(), 4);
    }

    #[test]
    fn only_repositories_on_known_hosts_can_be_installed() {
        assert!(installable("https://github.com/a/b") && installable("https://GitHub.com/a/b/releases") && installable("https://codeberg.org/a/b/"));
        assert!(!installable("https://radicle.network/a/b") && !installable("http://github.com/a/b") && !installable("https://github.com/a/b c"));
    }

    #[test]
    fn the_program_is_chosen_for_this_card_and_installers_are_never_picked() {
        let all = [
            asset("port-launcher-amd.exe", 50),
            asset("port-launcher-nvidia.exe", 51),
            asset("port-launcher-arc.exe", 52),
            asset("Port-Setup.exe", 199),
            asset("port-linux.exe", 1),
        ];
        assert_eq!(pick(&all, &gpu(true, false)).unwrap().name, "port-launcher-amd.exe");
        assert_eq!(pick(&all, &gpu(false, true)).unwrap().name, "port-launcher-nvidia.exe");
        assert!(pick(&[asset("Port-Setup.exe", 1), asset("port.msi", 1), asset("port-src.zip", 1)], &gpu(false, false)).is_none());
        // a portable archive is the fallback when there is no single program
        assert_eq!(pick(&[asset("Port-Setup.exe", 1), asset("port-windows-x64.zip", 9)], &gpu(false, false)).unwrap().name, "port-windows-x64.zip");
        assert_eq!(pick(&[asset("port-windows-x64.zip", 1), asset("port.exe", 9)], &gpu(false, false)).unwrap().name, "port.exe");
        assert_eq!(pick(&[asset("a.exe", 20), asset("b.exe", 10)], &gpu(false, false)).unwrap().name, "b.exe");
    }
}
