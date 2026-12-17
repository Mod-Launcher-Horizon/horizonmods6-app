//! Puts the plugin loader (a `version.dll`, see the `hz-loader` crate) into the game folder together with the mods, so the
//! plugin DLLs of the switched-on mods are loaded when the game starts. It is applied and undone like a mod: the Ledger knows
//! both files, so stock launch and reset remove them. `horizon/plugins.list` names the DLLs (the `entry` files of the plugin
//! packs, wherever their `place` rules put them) in the person's Sequence order.
use super::{Backend, Res};
use hz_apply::{Plan, PlaceRule, PlanMod, SafePath};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The loader, built by `build.rs`; empty where it cannot run (not Windows, or a debug build where it failed to build).
const LOADER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/version.dll"));
/// Not a mod anyone can publish (idents are `author/name`), so it can never clash with one.
pub(crate) const LOADER_IDENT: &str = "horizon-loader";
const FILE: &str = "version.dll";
const LIST: &str = "plugins.list";

fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// The game-relative path of every plugin DLL the plan installs (`.asi` files are DLLs under another name), in Sequence order.
fn plugin_list(mods: &[PlanMod], plan: &Plan) -> Vec<String> {
    let placed: HashMap<&PathBuf, &str> = plan.files.iter().map(|f| (&f.src, f.dest.as_str())).collect();
    let by_ident: HashMap<&str, &PlanMod> = mods.iter().map(|m| (m.ident.as_str(), m)).collect();
    let mut out = Vec::new();
    for m in plan.order.iter().filter_map(|i| by_ident.get(i.as_str())) {
        let Ok(text) = std::fs::read_to_string(m.staged.join("pack.json")) else { continue };
        let Ok(manifest) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
        for file in manifest["entry"].as_array().into_iter().flatten().filter_map(|e| e["file"].as_str()).filter(|f| [".dll", ".asi"].iter().any(|e| f.to_ascii_lowercase().ends_with(e))) {
            if let Some(dest) = placed.get(&m.staged.join(file)) {
                out.push((*dest).to_owned());
            }
        }
    }
    out
}

/// What to do about the loader for this launch.
#[derive(Debug)]
pub(crate) enum LoaderPlan {
    /// No plugin DLL is switched on, or this build cannot carry the loader.
    NotNeeded,
    /// Another `version.dll` (usually another mod loader) is in the game folder; it is left alone and plugins will not load.
    Foreign,
    Place(PlanMod),
}

/// `plan` is the plan of the switched-on mods without the loader.
pub(crate) fn decide(root: &Path, game: &Path, mods: &[PlanMod], plan: &Plan, loader: &[u8]) -> Res<LoaderPlan> {
    let list = plugin_list(mods, plan);
    if loader.is_empty() || list.is_empty() {
        return Ok(LoaderPlan::NotNeeded);
    }
    if let Ok(existing) = std::fs::read(game.join(FILE))
        && digest(&existing) != digest(loader)
    {
        return Ok(LoaderPlan::Foreign);
    }
    let staged = root.join("loader");
    std::fs::create_dir_all(&staged)?;
    let file = staged.join(FILE);
    if std::fs::read(&file).map_or(true, |b| digest(&b) != digest(loader)) {
        std::fs::write(&file, loader)?;
    }
    std::fs::write(staged.join(LIST), list.join("\n"))?;
    let rule = |src: &str, dest: &str| -> Res<PlaceRule> { Ok(PlaceRule { src: SafePath::parse(src)?, dest: Some(SafePath::parse(dest)?), dest_dir: false }) };
    Ok(LoaderPlan::Place(PlanMod {
        ident: LOADER_IDENT.to_owned(),
        rev: env!("CARGO_PKG_VERSION").to_owned(),
        staged,
        place: vec![rule(FILE, FILE)?, rule(LIST, &format!("horizon/{LIST}"))?],
        needs: vec![],
    }))
}

impl Backend {
    /// The loader as one more thing to apply, or what to tell the person. `mods` is the Safe-trial-filtered list.
    pub(crate) fn loader_for(&self, game: &Path, mods: &[PlanMod]) -> Res<Option<PlanMod>> {
        let plan = hz_apply::plan(mods)?;
        match decide(&self.dirs.root, game, mods, &plan, LOADER)? {
            LoaderPlan::Place(m) => Ok(Some(m)),
            LoaderPlan::Foreign => {
                self.notice("loader", "Another version.dll is in the game folder, so HorizonMods left it alone and its plugins will not load. Remove that file (or the mod loader it belongs to) and launch again.");
                Ok(None)
            }
            LoaderPlan::NotNeeded => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hz_apply::StagedPack;
    use hz_bench::PackFolder;

    fn staged(dir: &Path, name: &str, p: PackFolder) -> PlanMod {
        let d = dir.join(name);
        p.write_dir(&d);
        StagedPack::open(&d).unwrap().to_plan_mod()
    }

    #[test]
    fn the_loader_comes_only_with_plugin_dlls_in_sequence_order_and_never_over_a_foreign_file() {
        let t = tempfile::tempdir().unwrap();
        let (root, game) = (t.path().join("root"), t.path().join("game"));
        std::fs::create_dir_all(&game).unwrap();
        let cfg = staged(t.path(), "cfg", PackFolder::new("ann/cfg", "1.0.0").file("a.ini", b"x").place("a.ini", Some("game:/horizon/cfg/a.ini")));
        // the DLL lands in a folder of its own (the usual way), and a second pack in another
        let one = staged(t.path(), "one", PackFolder::new("ann/one", "1.0.0").file("native/one.dll", b"1").file("native/dep.dll", b"d").place("native/", Some("game:/horizon/plugins/ann/one/")).plugin("native/one.dll"));
        let two = staged(t.path(), "two", PackFolder::new("bob/two", "1.0.0").file("two.asi", b"2").place("two.asi", Some("game:/horizon/plugins/two.asi")).plugin("two.asi"));
        let plan_of = |m: &[PlanMod]| hz_apply::plan(m).unwrap();

        let only_cfg = [cfg.clone()];
        assert!(matches!(decide(&root, &game, &only_cfg, &plan_of(&only_cfg), b"L").unwrap(), LoaderPlan::NotNeeded));
        let both = [two.clone(), one.clone()];
        assert!(matches!(decide(&root, &game, &both, &plan_of(&both), b"").unwrap(), LoaderPlan::NotNeeded));

        let LoaderPlan::Place(m) = decide(&root, &game, &both, &plan_of(&both), b"L").unwrap() else { panic!("loader expected") };
        assert_eq!(std::fs::read(m.staged.join(FILE)).unwrap(), b"L");
        // entries only (not the helper dep.dll), in the order of the Sequence
        assert_eq!(std::fs::read_to_string(m.staged.join(LIST)).unwrap(), "horizon/plugins/two.asi\nhorizon/plugins/ann/one/one.dll");

        // our own file left by the previous launch is fine; someone else's is not
        std::fs::write(game.join(FILE), b"L").unwrap();
        assert!(matches!(decide(&root, &game, &both, &plan_of(&both), b"L").unwrap(), LoaderPlan::Place(_)));
        std::fs::write(game.join(FILE), b"theirs").unwrap();
        assert!(matches!(decide(&root, &game, &both, &plan_of(&both), b"L").unwrap(), LoaderPlan::Foreign));
    }
}
