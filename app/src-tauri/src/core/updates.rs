//! Update checks. Mods are never updated to a version that does not support the player's game build.
use super::dto::{AppUpdate, ModUpdate, Transfer, UpdatePolicy, UpdateReport};
use super::time::iso_utc;
use super::{Backend, Res, require_ident};
use crate::error::{invalid, offline};
use hz_atlas::Compat;
use hz_vault::Source;
use semver::Version;
use serde_json::Value;

impl Backend {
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
                mods.push(ModUpdate { ident: ident.clone(), from: have.to_string(), to, policy: self.policy_for(ident), compatible });
            }
        }
        if !reached {
            return Err(offline("Could not reach the server to look for updates."));
        }
        let app = AppUpdate { current: env!("CARGO_PKG_VERSION").to_owned(), available: None, forced: false };
        Ok(UpdateReport { checked_at: iso_utc(self.now()), mods, app })
    }

    pub fn updates_apply_mod(&self, ident: &str) -> Res<Transfer> {
        require_ident(ident)?;
        let have = self.vault().installed()?.into_iter().filter(|i| i.ident == ident).filter_map(|i| Version::parse(&i.rev).ok()).max().ok_or_else(|| invalid("That mod is not installed."))?;
        let build = self.active_install().ok().and_then(|i| i.dto.build);
        let found = match self.index_for_install()? {
            Some(index) => Self::newer_in_index(&index, ident, &have, build.as_deref()),
            None => Self::newer_version(&self.gateway_get_json(&format!("mods/{ident}"))?, &have, build.as_deref()),
        };
        match found {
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
