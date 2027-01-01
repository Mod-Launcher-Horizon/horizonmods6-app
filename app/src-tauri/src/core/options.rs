//! Hands the options a player set in the Garage to the mods: at every launch with mods, `horizon/options/<owner>__<name>.json`
//! in the game folder holds the current value of each option the pack declares. The files are placed and removed like the
//! plugin loader's own (the Ledger knows them), so stock launch and reset take them out again. A change made to
//! one of them there is kept aside, never used: the person is told to set it in the Garage.
use super::plugin_loader::LOADER_IDENT;
use super::{Backend, Res};
use hz_apply::{PlaceRule, PlanMod, SafePath};
use serde_json::{Map, json};

const DIR: &str = "options";

/// Whether this is a file `with_options` places.
pub(crate) fn is_options_file(dest: &SafePath) -> bool {
    let name = dest.as_str().to_ascii_lowercase();
    name.strip_prefix("horizon/options/").is_some_and(|f| f.contains("__") && f.ends_with(".json"))
}

impl Backend {
    /// `own` is what the launcher places for this launch already (the plugin loader), if anything.
    pub(crate) fn with_options(&self, own: Option<PlanMod>, mods: &[PlanMod]) -> Res<Option<PlanMod>> {
        let staged = self.dirs.root.join("loader");
        let mut rules = Vec::new();
        for m in self.library_list()?.iter().filter(|m| !m.tunables.is_empty() && mods.iter().any(|p| p.ident == m.ident)) {
            let values: Map<String, serde_json::Value> = m.tunables.iter().map(|t| (t.key.clone(), t.value.clone())).collect();
            let text = serde_json::to_vec_pretty(&json!({ "schema": 1, "mod": m.ident, "rev": m.rev, "options": values })).unwrap_or_default();
            let name = format!("{DIR}/{}.json", m.ident.replace('/', "__"));
            let file = staged.join(&name);
            std::fs::create_dir_all(staged.join(DIR))?;
            let _ = std::fs::remove_file(&file); // a new file: the old one may be hard-linked into the game folder
            std::fs::write(&file, text)?;
            rules.push(PlaceRule { src: SafePath::parse(&name)?, dest: Some(SafePath::parse(&format!("horizon/{name}"))?), dest_dir: false });
        }
        if rules.is_empty() {
            return Ok(own);
        }
        let mut own = own.unwrap_or_else(|| PlanMod { ident: LOADER_IDENT.to_owned(), rev: env!("CARGO_PKG_VERSION").to_owned(), staged, place: vec![], needs: vec![] });
        own.place.extend(rules);
        Ok(Some(own))
    }
}
