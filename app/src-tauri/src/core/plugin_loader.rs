//! Puts the plugin loader (a `version.dll`, see the `hz-loader` crate) into the game folder together with the mods, so the
//! DLLs the mods place in `horizon/plugins/` are loaded when the game starts. It is applied and undone like a mod: the
//! Ledger knows the file, so stock launch and reset remove it.
use super::{Backend, Res};
use hz_apply::{PlaceRule, PlanMod, SafePath};
use sha2::{Digest, Sha256};
use std::path::Path;

/// The loader, built by `build.rs`; empty where it cannot run (not Windows, or a debug build where it failed to build).
const LOADER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/version.dll"));
/// Not a mod anyone can publish (idents are `author/name`), so it can never clash with one.
pub(crate) const LOADER_IDENT: &str = "horizon-loader";
const FILE: &str = "version.dll";

fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// Whether any switched-on mod puts files where the loader looks.
fn wants_plugins(mods: &[PlanMod]) -> bool {
    mods.iter().flat_map(|m| &m.place).filter_map(|r| r.dest.as_ref()).any(|d| d.as_str().to_ascii_lowercase().trim_end_matches('/').starts_with("horizon/plugins"))
}

/// What to do about the loader for this launch.
#[derive(Debug)]
pub(crate) enum LoaderPlan {
    /// No plugins are switched on, or this build cannot carry the loader.
    NotNeeded,
    /// Another `version.dll` (usually another mod loader) is in the game folder; it is left alone and plugins will not load.
    Foreign,
    Place(PlanMod),
}

pub(crate) fn decide(root: &Path, game: &Path, mods: &[PlanMod], loader: &[u8]) -> Res<LoaderPlan> {
    if loader.is_empty() || !wants_plugins(mods) {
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
    let name = SafePath::parse(FILE)?;
    Ok(LoaderPlan::Place(PlanMod {
        ident: LOADER_IDENT.to_owned(),
        rev: env!("CARGO_PKG_VERSION").to_owned(),
        staged,
        place: vec![PlaceRule { src: name.clone(), dest: Some(name), dest_dir: false }],
        needs: vec![],
    }))
}

impl Backend {
    /// The loader as one more thing to apply, or what to tell the person. `mods` is the Safe-trial-filtered list.
    pub(crate) fn loader_for(&self, game: &Path, mods: &[PlanMod]) -> Res<Option<PlanMod>> {
        match decide(&self.dirs.root, game, mods, LOADER)? {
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

    fn modded(dest: &str) -> PlanMod {
        PlanMod { ident: "a/b".into(), rev: "1.0.0".into(), staged: "x".into(), place: vec![PlaceRule { src: SafePath::parse("x.dll").unwrap(), dest: Some(SafePath::parse(dest).unwrap()), dest_dir: false }], needs: vec![] }
    }

    #[test]
    fn the_loader_comes_only_with_plugins_and_never_over_a_foreign_file() {
        let t = tempfile::tempdir().unwrap();
        let (root, game) = (t.path().join("root"), t.path().join("game"));
        std::fs::create_dir_all(&game).unwrap();
        assert!(matches!(decide(&root, &game, &[modded("horizon/cfg/a.ini")], b"L").unwrap(), LoaderPlan::NotNeeded));
        assert!(matches!(decide(&root, &game, &[modded("horizon/plugins/a.dll")], b"").unwrap(), LoaderPlan::NotNeeded));
        let LoaderPlan::Place(m) = decide(&root, &game, &[modded("horizon/plugins/a.dll")], b"L").unwrap() else { panic!("loader expected") };
        assert_eq!(std::fs::read(m.staged.join(FILE)).unwrap(), b"L");
        // our own file left by the previous launch is fine; someone else's is not
        std::fs::write(game.join(FILE), b"L").unwrap();
        assert!(matches!(decide(&root, &game, &[modded("horizon/plugins/a.dll")], b"L").unwrap(), LoaderPlan::Place(_)));
        std::fs::write(game.join(FILE), b"theirs").unwrap();
        assert!(matches!(decide(&root, &game, &[modded("horizon/plugins/a.dll")], b"L").unwrap(), LoaderPlan::Foreign));
    }
}
