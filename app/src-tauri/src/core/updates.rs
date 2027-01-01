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
        let refused_by: Vec<_> = self.needed_by(ident).ok()?.into_iter().filter(|(_, range)| !super::sequence::accepts(range, to)).map(|(ident, range)| super::dto::RefusedBy { ident, range }).collect();
        (adds_code || pinned_rev.is_some() || !refused_by.is_empty()).then(|| HeldUpdate { ident: ident.to_owned(), to: to.to_owned(), adds_code, pinned_rev, refused_by })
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

    /// `updates_apply_mod` after the person said yes to what `updates_held` told them: a pinned mod is unpinned, so the new
    /// version is the one in use.
    pub fn updates_apply_held(&self, ident: &str) -> Res<Transfer> {
        let t = self.apply_update(ident, true)?;
        self.library_pin_version(ident, None)?;
        Ok(t)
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
        let mut report = UpdateReport { checked_at: iso_utc(self.now()), mods, app };
        self.hold_what_stops_the_launch(&mut report)?;
        Ok(report)
    }

    /// An automatic update must leave the switched-on mods working with each other. One that another mod does not accept, or that
    /// needs something that is not on, is only offered, and that is said once. Updates that fit together are done together.
    /// The library is shared, so the same goes for the mods that are on in every other loadout.
    fn hold_what_stops_the_launch(&self, report: &mut UpdateReport) -> Res<()> {
        type Needs = Vec<(String, String)>;
        // one that only another mod minds is weighed here: that mod may get an update too
        if let Ok(Some(index)) = self.index_for_install() {
            for m in report.mods.iter_mut().filter(|m| m.policy == UpdatePolicy::Notify && self.policy_for(&m.ident) == UpdatePolicy::Auto) {
                if self.held_update(&index, &m.ident, &m.to).is_some_and(|h| !h.adds_code && h.pinned_rev.is_none()) {
                    m.policy = UpdatePolicy::Auto;
                }
            }
        }
        let installed = self.installed_revs()?;
        // each switched-on mod with its version, what that needs, and whether it stays at it: first of the loadout in use, then of the others
        type Now = std::collections::BTreeMap<String, ((String, Needs), bool)>;
        let (active, entries) = self.active_entries()?;
        let mut loadouts = vec![(None, entries)];
        {
            let v = self.vault();
            for game in v.games()? {
                for lo in v.loadouts(game.id)?.into_iter().filter(|lo| lo.id != active.id) {
                    loadouts.push((Some(lo.name), v.entries(lo.id)?));
                }
            }
        }
        let sets: Vec<(Option<String>, Now)> = loadouts
            .into_iter()
            .map(|(name, entries)| {
                let on = entries.into_iter().filter(|e| e.enabled).filter_map(|e| {
                    let rev = Self::effective_rev(&e, installed.get(&e.ident)?)?;
                    let needs = self.manifest_of(&e.ident, &rev)?.needs.into_iter().map(|n| (n.ident, n.range)).collect();
                    let pinned = e.pinned_rev.as_ref() == Some(&rev);
                    Some((e.ident, ((rev, needs), pinned)))
                });
                (name, on.collect())
            })
            .collect();
        let mut next: std::collections::BTreeMap<String, (String, Needs)> = auto_targets(report)
            .into_iter()
            .filter_map(|(ident, to)| {
                // without an answer the new version is taken to need what the one here does
                let page = self.gateway_get_json(&format!("mods/{ident}")).unwrap_or_default();
                let version = page["versions"].as_array().and_then(|all| all.iter().find(|v| v["rev"] == to.as_str()));
                let said = version.and_then(|v| v["requires"]["needs"].as_array()).map(|n| n.iter().filter_map(|n| Some((n["ident"].as_str()?.to_owned(), n["range"].as_str()?.to_owned()))).collect());
                let needs = said.or_else(|| sets.iter().find_map(|(_, now)| Some(now.get(&ident)?.0.1.clone())))?;
                Some((ident, (to, needs)))
            })
            .collect();
        let fits = |range: &str, have: Option<&(String, Needs)>| have.is_some_and(|(rev, _)| super::sequence::accepts(range, rev));
        loop {
            let stops = sets.iter().find_map(|(loadout, now)| {
                let before = |ident: &str| now.get(ident).map(|(have, _)| have);
                let after = |ident: &str| now.get(ident).and_then(|(have, pinned)| if *pinned { Some(have) } else { next.get(ident).or(Some(have)) });
                now.iter().find_map(|(m, ((_, needs_now), pinned))| {
                    let (_, needs) = after(m)?;
                    let (need, range) = needs.iter().find(|(n, range)| !fits(range, after(n)) && !needs_now.iter().any(|(was, range)| was == n && !fits(range, before(n))))?;
                    // the needed mod's update is to blame, unless it is the other's new version that asks for something else
                    let own = after(need) == before(need) || !pinned && next.contains_key(m) && !needs_now.iter().any(|(was, range)| was == need && !fits(range, after(need)));
                    Some((if own { m } else { need }.clone(), m.clone(), need.clone(), range.clone(), loadout.clone()))
                })
            });
            let Some((held, by, need, range, loadout)) = stops else { return Ok(()) };
            let Some((to, _)) = next.remove(&held) else { return Ok(()) };
            if let Some(m) = report.mods.iter_mut().find(|m| m.ident == held) {
                m.policy = UpdatePolicy::Notify;
            }
            let (here, there) = loadout.map_or_else(|| ("here".to_owned(), String::new()), |name| (format!("in your loadout \"{name}\""), format!(" in your loadout \"{name}\"")));
            let (key, in_range) = (format!("update.left.{held}"), if range == "*" { String::new() } else { format!(" in version {range}") });
            if self.kv(&key).as_deref() != Some(to.as_str()) {
                self.set_kv(&key, &to)?;
                self.notice("updates", &if held == by {
                    format!("{held} {to} was not installed by itself: it needs {need}{in_range}, which is not switched on {here}. You can still choose it in Updates.")
                } else {
                    format!("{held} {to} was not installed by itself: {by} needs it{in_range}{there}, so the game would not start. You can still choose it in Updates.")
                });
            }
        }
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
                None if !held.adds_code && !held.refused_by.is_empty() => format!("{ident} was left out: {} needs it in version {}, so the game would not start with {to}. Its own Update button tells you more.", held.refused_by[0].ident, held.refused_by[0].range),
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
