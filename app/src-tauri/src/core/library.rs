//! Installed mods: what is on disk, what the active loadout says about each, and the edits the Garage makes.
use super::dto::{Compat, FileHash, LibraryMod, Transfer, NeedsOther, Tunable};
use super::revoked::revoked_text;
use super::{Backend, Res, lock, require_ident, require_rev};
use crate::error::{invalid, not_found};
use hz_apply::StagedPack;
use hz_atlas::Compat as AtlasCompat;
use hz_pack::PackManifest;
use hz_pack::manifest::{PackClass, TunableKind};
use hz_vault::{Entry, InstalledMod, Loadout, Source, Vault};
use semver::Version;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

pub(crate) fn newest_first(revs: &mut [String]) {
    revs.sort_by_cached_key(|r| std::cmp::Reverse(Version::parse(r).ok()));
}

fn class_name(c: &PackClass) -> String {
    serde_json::to_value(c).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
}

fn capitalised(s: &str) -> String {
    let mut cs = s.chars();
    cs.next().map_or_else(String::new, |f| f.to_uppercase().chain(cs).collect())
}

fn compat_dto(c: AtlasCompat) -> Compat {
    match c {
        AtlasCompat::Compatible => Compat::Compatible,
        AtlasCompat::NeedsUpdate => Compat::NeedsUpdate,
        AtlasCompat::Incompatible => Compat::Incompatible,
        AtlasCompat::Unknown => Compat::Unknown,
    }
}

/// Checks an option change against what the pack declared; returns the value to store.
pub(crate) fn check_tunable(m: &PackManifest, key: &str, value: Value) -> Res<Value> {
    let t = m.tunables.iter().find(|t| t.key == key).ok_or_else(|| invalid(format!("This mod has no option called \"{key}\".")))?;
    let bad = || invalid(match &t.kind {
        TunableKind::Number { min, max, .. } => format!("\"{}\" takes a number from {min} to {max}.", t.label),
        _ => format!("That value is not allowed for \"{}\".", t.label),
    });
    match &t.kind {
        TunableKind::Toggle { .. } => value.is_boolean().then_some(value).ok_or_else(bad),
        TunableKind::Number { min, max, .. } => match value.as_f64() {
            Some(n) if (*min..=*max).contains(&n) => Ok(value),
            _ => Err(bad()),
        },
        TunableKind::Choice { choices, .. } => match value.as_str() {
            Some(s) if choices.iter().any(|c| c == s) => Ok(value),
            _ => Err(bad()),
        },
    }
}

/// Stores the entries `active_entries` gave out. What the loadout holds besides them, its mods that are not installed, stays in it,
/// each behind the entry it stood behind.
pub(crate) fn save_entries(v: &Vault, loadout: i64, entries: &[Entry]) -> Res<()> {
    let stored = v.entries(loadout)?;
    let mut out = entries.to_vec();
    for (n, e) in stored.iter().enumerate() {
        let at = |ident: &str| out.iter().position(|o| o.ident == ident);
        if at(&e.ident).is_none() {
            let behind = n.checked_sub(1).and_then(|before| at(&stored[before].ident)).map_or(0, |i| i + 1);
            out.insert(behind, e.clone());
        }
    }
    if out != stored {
        v.set_entries(loadout, &out)?;
    }
    Ok(())
}

impl Backend {
    pub(crate) fn staged_dir(&self, ident: &str, rev: &str) -> PathBuf {
        self.dirs.staging.join(format!("{}@{rev}", ident.replace('/', "__")))
    }

    pub(crate) fn manifest_of(&self, ident: &str, rev: &str) -> Option<PackManifest> {
        let bytes = std::fs::read(self.staged_dir(ident, rev).join("pack.json")).ok()?;
        super::transfers::validate_accepted(serde_json::from_slice(&bytes).ok()?).ok()
    }

    /// Turning on a mod next to one it says it cannot work with (or that says so about it) is refused, with both names.
    fn refuse_if_clashing(&self, m: &LibraryMod, all: &[LibraryMod]) -> Res<()> {
        let Some(other) = all.iter().find(|o| o.enabled && o.ident != m.ident && (m.clashes.contains(&o.ident) || o.clashes.contains(&m.ident))) else { return Ok(()) };
        let who = if m.clashes.contains(&other.ident) { &m.title } else { &other.title };
        Err(invalid(format!("{} and {} do not work together, says {who}. {} is on: switch it off first.", m.title, other.title, other.title)))
    }

    pub(crate) fn register_installed(&self, staged: &StagedPack, source: Source, size: u64) -> Res<()> {
        let m = &staged.manifest;
        Ok(self.vault().upsert_installed(&InstalledMod { ident: m.ident.clone(), rev: m.rev.to_string(), source, size, installed_at: self.now() })?)
    }

    /// After `rev` of `ident` was downloaded: older downloaded versions leave the disk. Kept are the one right before it
    /// (to fall back on), every version a loadout is pinned to, and anything installed from a file (it can't be got again).
    pub(crate) fn prune_old_revs(&self, ident: &str, rev: &str) -> Res<()> {
        let Ok(new) = Version::parse(rev) else { return Ok(()) };
        // newest first, then withdrawn, then revoked: the first older one is the best to fall back on
        let older: Vec<String> = self.installed_revs()?.remove(ident).unwrap_or_default();
        let v = self.vault();
        let downloaded: Vec<String> = v.installed()?.into_iter().filter(|m| m.ident == ident && m.source == Source::Platform).map(|m| m.rev).collect();
        let older: Vec<String> = older.into_iter().filter(|r| downloaded.contains(r) && Version::parse(r).is_ok_and(|r| r < new)).collect();
        // the library is shared by every game folder, so a pin in any of their loadouts counts
        let mut pinned = Vec::new();
        for game in v.games()? {
            for lo in v.loadouts(game.id)? {
                pinned.extend(v.entries(lo.id)?.into_iter().filter(|e| e.ident == ident).filter_map(|e| e.pinned_rev));
            }
        }
        let gone: Vec<String> = older.into_iter().skip(1).filter(|r| !pinned.contains(r)).collect();
        for r in &gone {
            v.remove_installed(ident, r)?;
        }
        drop(v);
        for r in &gone {
            let _ = std::fs::remove_dir_all(self.staged_dir(ident, r));
        }
        Ok(())
    }

    /// Installed revisions per mod, newest first, then withdrawn ones, then revoked ones: with an unpinned mod the first is
    /// the one that runs, so getting an older offered version while a withdrawn or revoked one is installed switches to it.
    pub(crate) fn installed_revs(&self) -> Res<BTreeMap<String, Vec<String>>> {
        let mut by: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for m in self.vault().installed()? {
            by.entry(m.ident).or_default().push(m.rev);
        }
        for (ident, v) in by.iter_mut() {
            newest_first(v);
            // stable: newest first within each group
            v.sort_by_key(|r| (self.revocation_reason(ident, r).is_some(), self.withdrawn_state(ident, r).is_some()));
        }
        Ok(by)
    }

    /// The pinned revision if it is still installed, else the newest one.
    pub(crate) fn effective_rev(entry: &Entry, revs: &[String]) -> Option<String> {
        entry.pinned_rev.iter().find(|p| revs.contains(p)).or(revs.first()).cloned()
    }

    /// The active loadout's entries, brought in line with what is installed: new mods are appended switched off and saved, and
    /// those that are not installed are left out here. Their stored entries stay, so that a mod of a shared loadout is on once
    /// it is installed.
    pub(crate) fn active_entries(&self) -> Res<(Loadout, Vec<Entry>)> {
        let lo = self.active_loadout()?;
        let installed = self.installed_revs()?;
        let v = self.vault();
        let stored = v.entries(lo.id)?;
        let mut entries: Vec<Entry> = stored.iter().filter(|e| installed.contains_key(&e.ident)).cloned().collect();
        let known: BTreeSet<String> = entries.iter().map(|e| e.ident.clone()).collect();
        entries.extend(installed.keys().filter(|i| !known.contains(*i)).map(|i| Entry { ident: i.clone(), enabled: false, pinned_rev: None, tunables: json!({}) }));
        save_entries(&v, lo.id, &entries)?;
        Ok((lo, entries))
    }

    pub(crate) fn edit_entries<R>(&self, f: impl FnOnce(&mut Vec<Entry>, &BTreeMap<String, Vec<String>>) -> Res<R>) -> Res<R> {
        let _one = lock(&self.entries);
        let (lo, mut entries) = self.active_entries()?;
        let installed = self.installed_revs()?;
        let out = f(&mut entries, &installed)?;
        save_entries(&self.vault(), lo.id, &entries)?;
        self.touch_loadout(lo.id)?;
        Ok(out)
    }

    pub fn library_list(&self) -> Res<Vec<LibraryMod>> {
        let (_, entries) = self.active_entries()?;
        let installed = self.installed_revs()?;
        let build = self.active_install().ok().and_then(|i| i.dto.build);
        let mut mods: Vec<LibraryMod> = entries.iter().filter_map(|e| installed.get(&e.ident).map(|revs| self.mod_dto(e, revs, build.as_deref()))).collect();
        let mut added: BTreeMap<String, i64> = BTreeMap::new();
        for m in self.vault().installed().unwrap_or_default() {
            let at = added.entry(m.ident).or_default();
            *at = (*at).max(m.installed_at);
        }
        mods.iter_mut().for_each(|m| m.added_at = added.get(&m.ident).copied().unwrap_or(0));
        let on: Vec<_> = mods.iter().filter(|m| m.enabled).map(|m| (m.ident.clone(), m.rev.clone())).collect();
        for (ident, need, have, range) in self.wrong_versions(&on) {
            if let Some(m) = mods.iter_mut().find(|m| m.ident == ident) {
                m.needs_other.push(NeedsOther { ident: need, have, range });
            }
        }
        Ok(mods)
    }

    fn mod_dto(&self, e: &Entry, revs: &[String], build: Option<&str>) -> LibraryMod {
        let rev = Self::effective_rev(e, revs).unwrap_or_default();
        let owner = e.ident.split('/').next().unwrap_or_default().to_owned();
        let other_revs = revs.iter().filter(|r| **r != rev).cloned().collect();
        let withdrawn = self.withdrawn_state(&e.ident, &rev);
        let base = LibraryMod {
            ident: e.ident.clone(),
            title: e.ident.clone(),
            owner,
            topic: String::new(),
            class: "asset".into(),
            rev: rev.clone(),
            added_at: 0,
            other_revs,
            revoked_revs: self.revoked_revs(&e.ident, revs),
            pinned_rev: e.pinned_rev.clone(),
            enabled: e.enabled,
            compat: Compat::Unknown,
            scan: "unscanned",
            verified_creator: false,
            blurb: String::new(),
            size: revs.iter().map(|r| super::workshop::tree_size(&self.staged_dir(&e.ident, r))).sum(),
            needs: vec![],
            needs_other: vec![],
            clashes: vec![],
            files: vec![],
            load_after: vec![],
            tunables: vec![],
            host_note: None,
            starts_game: false,
            starts_with: None,
            damaged: false,
            review: "unknown",
            revoked: self.revocation_reason(&e.ident, &rev),
            withdrawn: withdrawn.is_some(),
            offered_rev: withdrawn.flatten(),
            external_needs: vec![],
            native_code: false,
            code_changed: self.kv(&super::index::code_changed_key(&e.ident, &rev)).as_deref() == Some("1"),
            licence: String::new(),
            permissions: vec![],
            features: vec![],
        };
        // Every release is scanned before moderators can publish it, so only an exact copy of one may be called clean.
        let review = self.review_state(&e.ident, &rev);
        let base = LibraryMod { review, scan: if review == "reviewed" { "clean" } else { "unscanned" }, ..base };
        let Some(m) = self.manifest_of(&e.ident, &rev) else { return LibraryMod { damaged: true, blurb: "This mod's files are missing or damaged. Press Repair to download them again.".into(), ..base } };
        let files = StagedPack::open(&self.staged_dir(&e.ident, &rev))
            .and_then(|s| hz_apply::plan(&[s.to_plan_mod()]))
            .map(|p| p.files.iter().map(|f| f.dest.as_str().to_owned()).collect())
            .unwrap_or_default();
        let tunables = m
            .tunables
            .iter()
            .map(|t| {
                let (kind, default) = match &t.kind {
                    TunableKind::Toggle { default } => ("toggle", json!(default)),
                    TunableKind::Number { default, .. } => ("number", json!(default)),
                    TunableKind::Choice { default, .. } => ("choice", json!(default)),
                };
                let choices = if let TunableKind::Choice { choices, .. } = &t.kind { choices.clone() } else { vec![] };
                // checked again here, where the Garage and the options file read it: a stored value the pack does not allow is never used
                let value = e.tunables.get(&t.key).cloned().and_then(|v| check_tunable(&m, &t.key, v).ok()).unwrap_or(default);
                let range = if let TunableKind::Number { min, max, .. } = &t.kind { Some([*min, *max]) } else { None };
                Tunable { key: t.key.clone(), label: t.label.clone(), kind, value, choices, range }
            })
            .collect();
        let needs: Vec<String> = m.needs.iter().map(|n| n.ident.clone()).collect();
        LibraryMod {
            title: m.title,
            topic: m.topics.first().map(|t| capitalised(t)).unwrap_or_default(),
            class: class_name(&m.class),
            compat: match build {
                // what the creator said after the pack was made
                Some(b) if self.kv(&super::updates::works_key(&e.ident, &rev, b)).as_deref() == Some("1") => Compat::Compatible,
                _ => compat_dto(hz_atlas::compare_builds(build, &m.target.builds)),
            },
            blurb: m.blurb,
            load_after: needs.clone(),
            needs,
            clashes: m.clashes,
            external_needs: m.external_needs.unwrap_or_default(),
            files,
            tunables,
            starts_game: m.launch.is_some(),
            starts_with: m.launch.map(|l| l.exe),
            native_code: super::index::holds_code(&self.staged_dir(&e.ident, &rev)),
            licence: m.licence.clone(),
            permissions: m.permissions.clone().unwrap_or_default(),
            features: m
                .features
                .as_ref()
                .map(|f| {
                    [("menu", f.menu), ("spawns", f.spawns), ("playerState", f.player_state), ("economy", f.economy), ("network", f.network)]
                        .into_iter()
                        .filter(|(_, on)| *on == Some(true))
                        .map(|(name, _)| name.to_owned())
                        .collect()
                })
                .unwrap_or_default(),
            host_note: m.requires.as_ref().and_then(|r| {
                let port = if r.ports.is_empty() { None } else { self.active_port() };
                super::ports::host_note(r, super::ports::host_gpu(), super::ports::host_os(), port.as_deref())
            }),
            ..base
        }
    }

    /// Hashes any file (a download, before it is packed or installed). Nothing is opened or run.
    pub fn file_hash(&self, raw: &str) -> Res<FileHash> {
        let path = std::path::Path::new(raw.trim()).canonicalize().map_err(|_| not_found(format!("File not found: {raw}")))?;
        if !path.is_file() {
            return Err(invalid("Pick a file."));
        }
        Ok(FileHash { sha256: hz_pack::hash::sha256_file(&path)?, size: std::fs::metadata(&path)?.len() })
    }

    pub fn library_install_from_file(&self, raw: &str) -> Res<LibraryMod> {
        let path = super::paths::existing_file(raw, "hzpack")?;
        let manifest = super::transfers::read_pack_manifest(&path)?;
        // A file from elsewhere: if it is exactly a reviewed release it counts as one; a revoked release is refused.
        let sha = hz_pack::hash::sha256_file(&path)?;
        if let Some(reason) = self.revocation_reason(&manifest.ident, &manifest.rev) {
            return Err(invalid(format!("{} {} {}, so it is not installed.", manifest.ident, manifest.rev, revoked_text(&reason))));
        }
        // The hash recorded below must be of the files that are staged: a copy of this version unpacked from another file, or
        // changed on disk, is replaced by this file's, never reused under its hash.
        let staged = hz_apply::stage_exact(&path, &self.dirs.staging)?;
        self.remember_pack_sha(&manifest.ident, &manifest.rev, &sha);
        let _ = self.set_kv(&super::index::code_changed_key(&manifest.ident, &manifest.rev), "0"); // a fresh copy; the next launch checks it again
        self.register_installed(&staged, Source::Local, std::fs::metadata(&path)?.len())?;
        let ident = staged.manifest.ident;
        self.library_list()?.into_iter().find(|m| m.ident == ident).ok_or_else(|| not_found("The mod was installed but could not be listed."))
    }

    /// The switched-on mods that need `ident`: taking it away would make the next launch fail. Mods that `ident` itself needs
    /// are left out: they need each other in a loop, which cannot be launched anyway, and one of them has to go first.
    fn dependents_of(&self, ident: &str) -> Res<Vec<String>> {
        let (_, entries) = self.active_entries()?;
        let installed = self.installed_revs()?;
        // a mod whose files are damaged says nothing about its needs; those of the others still count
        let on: Vec<(&str, Vec<String>)> = entries
            .iter()
            .filter(|e| e.enabled)
            .filter_map(|e| {
                let m = self.manifest_of(&e.ident, &Self::effective_rev(e, installed.get(&e.ident)?)?)?;
                Some((e.ident.as_str(), m.needs.into_iter().map(|n| n.ident).collect()))
            })
            .collect();
        let mut needed = BTreeSet::new();
        let mut todo = vec![ident];
        while let Some(i) = todo.pop() {
            for n in on.iter().filter(|(m, _)| *m == i).flat_map(|(_, needs)| needs) {
                if needed.insert(n.as_str()) {
                    todo.push(n);
                }
            }
        }
        Ok(on.iter().filter(|(m, needs)| *m != ident && !needed.contains(m) && needs.iter().any(|n| n == ident)).map(|(m, _)| (*m).to_owned()).collect())
    }

    fn refuse_if_needed(&self, ident: &str, what: &str) -> Res<()> {
        let who = self.dependents_of(ident).unwrap_or_default();
        if who.is_empty() {
            return Ok(());
        }
        Err(invalid(format!("{} {} {ident}. Switch {} off first, then {what}.", who.join(", "), if who.len() == 1 { "needs" } else { "need" }, if who.len() == 1 { "that mod" } else { "those mods" })))
    }

    /// Downloads a mod's files again when the copy HorizonMods keeps is gone or damaged. Only for mods that came from the
    /// platform: the server hands out the file with its hash, so the new copy is checked like the first one.
    pub fn library_repair(&self, ident: &str) -> Res<Transfer> {
        require_ident(ident)?;
        self.require_game_stopped()?;
        let (_, entries) = self.active_entries()?;
        let installed = self.installed_revs()?;
        let e = entries.iter().find(|e| e.ident == ident).ok_or_else(|| not_found("That mod is not installed."))?;
        let rev = installed.get(ident).and_then(|r| Self::effective_rev(e, r)).ok_or_else(|| not_found("That mod is not installed."))?;
        // Missing files, or a reviewed release's files that changed on disk (the launch refuses it): both download again.
        if self.manifest_of(ident, &rev).is_some() && self.changed_reviewed_files(ident, &rev, true).is_none() {
            return Err(invalid(format!("The files of {ident} look fine.")));
        }
        let source = self.vault().installed()?.into_iter().find(|m| m.ident == ident && m.rev == rev).map(|m| m.source);
        if source != Some(Source::Platform) {
            return Err(invalid("This mod was installed from a file on this PC, so there is nothing to download again. Uninstall it and install the file again."));
        }
        // The files stay until the new copy is downloaded and checked (`unpack_replacing`): a failed Repair loses nothing.
        self.catalog_install(ident, Some(&rev))
    }

    pub fn library_uninstall(&self, ident: &str) -> Res<()> {
        require_ident(ident)?;
        self.require_game_stopped()?;
        if self.launch_busy() {
            // the launch reads this mod's files
            return Err(invalid("The game is starting. Wait until it runs, close it, then uninstall the mod."));
        }
        self.refuse_if_needed(ident, &format!("uninstall {ident}"))?;
        let revs = self.installed_revs()?.remove(ident).ok_or_else(|| not_found("That mod is not installed."))?;
        self.take_out_uninstalled(ident);
        let _one = lock(&self.entries);
        let v = self.vault();
        for rev in &revs {
            v.remove_installed(ident, rev)?;
        }
        // the library is shared by every game folder, so it leaves the loadouts of all of them
        for game in v.games()? {
            for lo in v.loadouts(game.id)? {
                let kept: Vec<Entry> = v.entries(lo.id)?.into_iter().filter(|e| e.ident != ident).collect();
                v.set_entries(lo.id, &kept)?;
            }
        }
        drop(v);
        // Staged copies are only a cache of what the vault knows; a leftover folder is harmless.
        for rev in &revs {
            let _ = std::fs::remove_dir_all(self.staged_dir(ident, rev));
        }
        Ok(())
    }

    pub fn library_set_enabled(&self, ident: &str, enabled: bool) -> Res<()> {
        self.require_game_stopped()?;
        if enabled
            && let Some(m) = self.library_list()?.into_iter().find(|m| m.ident == ident)
            && let Some(reason) = m.revoked
        {
            return Err(invalid(format!("{ident} {} {} and stays off. Remove it, or install another version.", m.rev, revoked_text(&reason))));
        }
        if enabled {
            self.refuse_adult_mod(ident)?;
        }
        if enabled {
            let all = self.library_list()?;
            if let Some(m) = all.iter().find(|m| m.ident == ident) {
                self.refuse_if_clashing(m, &all)?;
            }
        }
        if !enabled {
            self.refuse_if_needed(ident, &format!("switch off {ident}"))?;
        }
        self.edit_entries(|entries, _| {
            let e = entries.iter_mut().find(|e| e.ident == ident).ok_or_else(|| not_found("That mod is not installed."))?;
            e.enabled = enabled;
            Ok(())
        })
    }

    pub fn library_pin_version(&self, ident: &str, rev: Option<&str>) -> Res<()> {
        if let Some(r) = rev {
            require_rev(r)?;
            if let Some(reason) = self.revocation_reason(ident, r) {
                return Err(invalid(format!("{ident} {r} {}. Choose another version.", revoked_text(&reason))));
            }
        }
        self.edit_entries(|entries, installed| {
            let e = entries.iter_mut().find(|e| e.ident == ident).ok_or_else(|| not_found("That mod is not installed."))?;
            if let Some(r) = rev
                && !installed.get(ident).is_some_and(|revs| revs.iter().any(|x| x == r))
            {
                return Err(invalid(format!("Version {r} is not installed.")));
            }
            e.pinned_rev = rev.map(str::to_owned);
            self.keep_pin(ident);
            Ok(())
        })
    }

    pub fn library_set_tunable(&self, ident: &str, key: &str, value: Value) -> Res<()> {
        self.edit_entries(|entries, installed| {
            let e = entries.iter_mut().find(|e| e.ident == ident).ok_or_else(|| not_found("That mod is not installed."))?;
            let rev = installed.get(ident).and_then(|revs| Self::effective_rev(e, revs)).ok_or_else(|| not_found("That mod is not installed."))?;
            let manifest = self.manifest_of(ident, &rev).ok_or_else(|| invalid("This mod's files are missing."))?;
            let value = check_tunable(&manifest, key, value)?;
            if let Some(o) = e.tunables.as_object_mut() {
                o.insert(key.to_owned(), value);
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_first_orders_semver_not_text() {
        let mut v = vec!["1.9.0".to_owned(), "1.10.0".to_owned(), "0.1.0".to_owned()];
        newest_first(&mut v);
        assert_eq!(v, ["1.10.0", "1.9.0", "0.1.0"]);
    }

    #[test]
    fn capitalises() {
        assert_eq!(capitalised("visual"), "Visual");
        assert_eq!(capitalised(""), "");
    }
}
