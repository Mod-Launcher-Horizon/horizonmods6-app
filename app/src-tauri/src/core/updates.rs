//! Update checks. Mods are never updated to a version that does not support the player's game build.
use super::dto::{AppUpdate, HeldUpdate, ModUpdate, Transfer, UpdatePolicy, UpdateReport};
use super::time::iso_utc;
use super::{Backend, Res, require_ident};
use crate::error::{invalid, offline};
use hz_atlas::Compat;
use hz_vault::Source;
use semver::Version;
use serde_json::Value;

/// How often mods set to "Update automatically" are brought up to date, in seconds. The first background tick after the
/// app starts runs it too, when the last run is older than this.
const AUTO_EVERY_SECS: i64 = 3600;
const AUTO_KEY: &str = "update.auto.last";

/// The updates "Update automatically" installs: only mods set to it, and only to a version the game build supports.
pub(crate) fn auto_targets(report: &UpdateReport) -> Vec<(String, String)> {
    report.mods.iter().filter(|m| m.policy == UpdatePolicy::Auto && m.compatible).map(|m| (m.ident.clone(), m.to.clone())).collect()
}

/// Holds the version that unpins this mod once it is here, and the loadout that is about.
fn unpin_key(ident: &str) -> String {
    format!("update.unpin.{ident}")
}

pub(crate) fn works_key(ident: &str, rev: &str, build: &str) -> String {
    format!("works:{ident}:{rev}:{build}")
}

impl Backend {
    /// Called on every background tick: about once an hour, queues the newest compatible reviewed release of each mod set
    /// to "Update automatically". Not while the game runs or offline; a failure waits for the next run. Installing only
    /// adds the version to the library; the next modded launch uses it.
    pub(crate) fn auto_update_if_due(&self) {
        let now = self.deps.clock.now_unix();
        let last: i64 = self.kv_json(AUTO_KEY).unwrap_or(0);
        if now - last < AUTO_EVERY_SECS || !self.is_online() || self.is_game_running() {
            return;
        }
        let _ = self.set_kv_json(AUTO_KEY, &now);
        let Ok(report) = self.updates_check() else { return };
        for (ident, to) in auto_targets(&report) {
            if let Err(e) = self.catalog_install(&ident, Some(&to)) {
                self.note_no_space(&ident, &to, &e.message);
            }
        }
    }

    fn policy_for(&self, ident: &str) -> UpdatePolicy {
        self.kv_json(&format!("update.policy.{ident}")).unwrap_or(self.stored_settings().update_policy)
    }

    /// Newest published version that is newer than `have`, and whether it supports `build`.
    fn newer_version(detail: &Value, have: &Version, build: Option<&str>) -> Option<(String, bool)> {
        let versions = detail.get("versions")?.as_array()?;
        let v = versions.iter().find(|v| v.get("status").and_then(Value::as_str) == Some("published"))?;
        let rev = v.get("rev")?.as_str()?;
        if Version::parse(rev).ok()? <= *have {
            return None;
        }
        let targets: Vec<String> = v.get("builds")?.as_array()?.iter().filter_map(|b| b.as_str().map(str::to_owned)).collect();
        Some((rev.to_owned(), hz_atlas::compare_builds(build, &targets) == Compat::Compatible))
    }

    /// Newest reviewed release in the signed index that is newer than `have`, and whether it supports `build`.
    fn newer_in_index(index: &hz_index::Index, ident: &str, have: &Version, build: Option<&str>) -> Option<(String, bool)> {
        let r = index.latest(ident, "release")?;
        if Version::parse(&r.rev).ok()? <= *have {
            return None;
        }
        Some((r.rev.clone(), hz_atlas::compare_builds(build, &r.builds) == Compat::Compatible))
    }

    /// Why an update to `to` should not happen without the person's word, if there is a reason.
    fn held_update(&self, index: &hz_index::Index, ident: &str, to: &str) -> Option<HeldUpdate> {
        let installed = self.installed_revs().ok()?.remove(ident)?;
        let new_code = index.find(ident, to).is_some_and(|r| r.files.iter().any(|f| super::index::is_native_code(&f.path)));
        let adds_code = new_code && !installed.iter().any(|rev| super::index::holds_code(&self.staged_dir(ident, rev)));
        let pinned_rev = self.active_entries().ok()?.1.into_iter().find(|e| e.ident == ident).and_then(|e| e.pinned_rev).filter(|p| installed.contains(p));
        (adds_code || pinned_rev.is_some()).then(|| HeldUpdate { ident: ident.to_owned(), to: to.to_owned(), adds_code, pinned_rev })
    }

    /// The available updates that wait for the person's word, from the signed index that is already here.
    pub fn updates_held(&self) -> Res<Vec<HeldUpdate>> {
        let Ok(Some(index)) = self.index_for_install() else { return Ok(Vec::new()) };
        let installed: std::collections::BTreeSet<String> = self.vault().installed()?.into_iter().filter(|i| i.source == Source::Platform).map(|i| i.ident).collect();
        let revs = self.installed_revs()?;
        Ok(installed
            .iter()
            .filter_map(|ident| {
                let have = revs.get(ident)?.iter().filter_map(|r| Version::parse(r).ok()).max()?;
                let (to, _) = Self::newer_in_index(&index, ident, &have, None)?;
                self.held_update(&index, ident, &to)
            })
            .collect())
    }

    /// `updates_apply_mod` after the person said yes to what `updates_held` told them: a pinned mod is unpinned once the new
    /// version is here, so that is the one in use. A download that fails or is cancelled leaves the pin.
    pub fn updates_apply_held(&self, ident: &str) -> Res<Transfer> {
        let loadout = self.active_loadout()?.id;
        let t = self.apply_update(ident, true)?;
        self.set_kv_json(&unpin_key(ident), &(loadout, &t.rev))?;
        if self.vault().installed()?.iter().any(|m| m.ident == ident && m.rev == t.rev) {
            self.unpin_for(ident, &t.rev)?; // it was here before the line above
        }
        Ok(t)
    }

    /// `rev` has arrived: if it was asked for with "Unpin and update", the mod is unpinned in the loadout that was in use then.
    pub(crate) fn unpin_for(&self, ident: &str, rev: &str) -> Res<()> {
        let Some((loadout, _)) = self.kv_json::<(i64, String)>(&unpin_key(ident)).filter(|(_, r)| r == rev) else { return Ok(()) };
        self.keep_pin(ident);
        let _one = super::lock(&self.entries);
        let v = self.vault();
        let mut entries = v.entries(loadout)?;
        if let Some(e) = entries.iter_mut().find(|e| e.ident == ident) {
            e.pinned_rev = None;
            v.set_entries(loadout, &entries)?;
        }
        Ok(())
    }

    /// Forgets that an update was to unpin this mod: the person has said since what they want.
    pub(crate) fn keep_pin(&self, ident: &str) {
        if self.kv(&unpin_key(ident)).is_some_and(|v| !v.is_empty()) {
            let _ = self.set_kv(&unpin_key(ident), "");
        }
    }

    pub fn updates_check(&self) -> Res<UpdateReport> {
        self.index_refresh_unless_fresh(); // someone asked: offer what was approved minutes ago
        // With the signed index in use, updates are only reviewed releases; an expired index offers none.
        let index = self.index_for_install();
        let build = self.active_install().ok().and_then(|i| i.dto.build);
        let newest: std::collections::BTreeMap<String, Version> = {
            let mut m = std::collections::BTreeMap::new();
            for i in self.vault().installed()?.into_iter().filter(|i| i.source == Source::Platform) {
                if let Ok(v) = Version::parse(&i.rev) {
                    let e = m.entry(i.ident).or_insert_with(|| v.clone());
                    *e = (*e).clone().max(v);
                }
            }
            m
        };
        let mut mods = Vec::new();
        let mut reached = newest.is_empty();
        for (ident, have) in &newest {
            let found = match &index {
                Ok(Some(index)) => {
                    reached = true;
                    Self::newer_in_index(index, ident, have, build.as_deref())
                }
                Err(_) => {
                    reached = true;
                    None
                }
                Ok(None) => {
                    let Ok(detail) = self.gateway_get_json(&format!("mods/{ident}")) else { continue };
                    reached = true;
                    Self::newer_version(&detail, have, build.as_deref())
                }
            };
            if let Some((to, compatible)) = found {
                let held = matches!(&index, Ok(Some(index)) if self.held_update(index, ident, &to).is_some());
                let policy = match self.policy_for(ident) {
                    UpdatePolicy::Auto if held => UpdatePolicy::Notify, // this one is not done without asking
                    p => p,
                };
                mods.push(ModUpdate { ident: ident.clone(), from: have.to_string(), to, policy, compatible });
            }
        }
        if !reached {
            return Err(offline("Could not reach the server to look for updates."));
        }
        self.note_confirmed(&newest, build.as_deref());
        let app = AppUpdate { current: env!("CARGO_PKG_VERSION").to_owned(), available: None, forced: false, failed: false };
        Ok(UpdateReport { checked_at: iso_utc(self.now()), mods, app })
    }

    /// A creator can say after a game update that the version already here still works. Only mods whose pack does not name
    /// this build are asked about; the answer is remembered, so the Garage shows them as compatible.
    fn note_confirmed(&self, installed: &std::collections::BTreeMap<String, Version>, build: Option<&str>) {
        let Some(build) = build else { return };
        let Ok(mods) = self.library_list() else { return };
        for m in mods.into_iter().filter(|m| (m.compat == super::dto::Compat::NeedsUpdate || self.kv(&works_key(&m.ident, &m.rev, build)).is_some()) && installed.contains_key(&m.ident)) {
            let Ok(detail) = self.gateway_get_json(&format!("mods/{}", m.ident)) else { continue };
            let works = detail["versions"].as_array().is_some_and(|all| {
                all.iter().any(|v| v["rev"].as_str() == Some(m.rev.as_str()) && v["builds"].as_array().is_some_and(|b| b.iter().any(|x| x.as_str() == Some(build))))
            });
            // also how a creator taking it back reaches this computer
            if works || self.kv(&works_key(&m.ident, &m.rev, build)).is_some() {
                let _ = self.set_kv(&works_key(&m.ident, &m.rev, build), if works { "1" } else { "0" });
            }
        }
    }

    pub fn updates_apply_mod(&self, ident: &str) -> Res<Transfer> {
        self.apply_update(ident, false)
    }

    fn apply_update(&self, ident: &str, confirmed: bool) -> Res<Transfer> {
        require_ident(ident)?;
        let have = self.vault().installed()?.into_iter().filter(|i| i.ident == ident).filter_map(|i| Version::parse(&i.rev).ok()).max().ok_or_else(|| invalid("That mod is not installed."))?;
        let build = self.active_install().ok().and_then(|i| i.dto.build);
        let found = match self.index_for_install()? {
            Some(index) => Self::newer_in_index(&index, ident, &have, build.as_deref()),
            None => Self::newer_version(&self.gateway_get_json(&format!("mods/{ident}"))?, &have, build.as_deref()),
        };
        match found {
            Some((to, true)) if !confirmed && let Ok(Some(index)) = self.index_for_install() && let Some(held) = self.held_update(&index, ident, &to) => Err(invalid(match held.pinned_rev {
                Some(pin) => format!("{ident} was left out: you pinned it to {pin}. Its own Update button can unpin it."),
                None => format!("{ident} was left out: {to} contains a DLL or program for the first time. Its own Update button tells you more."),
            })),
            Some((to, true)) => self.catalog_install(ident, Some(&to)),
            Some((_, false)) => Err(invalid("The newest version does not support your game build yet, so it was not installed.")),
            None => Err(invalid("This mod is already up to date.")),
        }
    }

    pub fn updates_set_policy(&self, ident: &str, policy: UpdatePolicy) -> Res<()> {
        require_ident(ident)?;
        self.set_kv_json(&format!("update.policy.{ident}"), &policy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn report(mods: &[(&str, UpdatePolicy, bool)]) -> UpdateReport {
        UpdateReport {
            checked_at: String::new(),
            mods: mods.iter().map(|(i, p, c)| ModUpdate { ident: (*i).into(), from: "1.0.0".into(), to: "2.0.0".into(), policy: *p, compatible: *c }).collect(),
            app: AppUpdate { current: "0".into(), available: None, forced: false, failed: false },
        }
    }

    #[test]
    fn automatic_updates_take_only_mods_set_to_it_and_compatible() {
        let r = report(&[("a/auto", UpdatePolicy::Auto, true), ("b/auto-old-build", UpdatePolicy::Auto, false), ("c/tell", UpdatePolicy::Notify, true), ("d/never", UpdatePolicy::Never, true)]);
        assert_eq!(auto_targets(&r), vec![("a/auto".into(), "2.0.0".into())]);
    }

    #[test]
    fn only_newer_published_and_compatible_versions_count() {
        let detail = json!({"versions":[
            {"rev":"2.0.0","status":"published","builds":["1.0.3"]},
            {"rev":"1.0.0","status":"published","builds":["1.0.2"]}]});
        let have = Version::new(1, 0, 0);
        assert_eq!(Backend::newer_version(&detail, &have, Some("1.0.3")), Some(("2.0.0".into(), true)));
        assert_eq!(Backend::newer_version(&detail, &have, Some("1.0.2")), Some(("2.0.0".into(), false)));
        assert_eq!(Backend::newer_version(&detail, &Version::new(2, 0, 0), Some("1.0.3")), None);
        assert_eq!(Backend::newer_version(&json!({"versions":[{"rev":"3.0.0","status":"yanked","builds":["1.0"]}]}), &have, None), None);
    }
}
