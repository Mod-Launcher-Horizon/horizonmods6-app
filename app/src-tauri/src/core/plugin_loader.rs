//! Puts the plugin loader (an `xinput1_4.dll`, see the `hz-loader` crate) into the game folder together with the mods, so the
//! plugin DLLs of the switched-on mods are loaded when the game starts. It is applied and undone like a mod: the Ledger knows
//! both files, so stock launch and reset remove them. `horizon/plugins.list` names the DLLs (the `entry` files of the plugin
//! packs, wherever their `place` rules put them) in the person's Sequence order.
//!
//! The game ports run the game inside their own process and load XInput from their own folder first, so an `xinput1_4.dll` there is how a mod loader (ViceHook, VISE, this one) gets in; a `version.dll` is never looked at. Darner loads the `.dll` and `.asi` files of a `mods` folder next to
//! `darner.exe` itself (and Kelvaroq, which does neither, is gone), so for it the plugins are copied there instead and there is
//! no proxy DLL at all (see `Host`).
use super::{Backend, Res};
use hz_apply::{Plan, PlaceRule, PlanMod, SafePath};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The loader, built by `build.rs`; empty where it cannot run (not Windows, or a debug build where it failed to build).
const LOADER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/xinput1_4.dll"));
/// Not a mod anyone can publish (idents are `author/name`), so it can never clash with one.
pub(crate) const LOADER_IDENT: &str = "horizon-loader";
const FILE: &str = "xinput1_4.dll";
const LIST: &str = "plugins.list";

fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// How the active port wants its plugins delivered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Host {
    /// The proxy `xinput1_4.dll` beside the port's exe loads them. shortcut: it goes in the game folder, so it only works when the port's exe is there too (Darner's always is); a port started from another folder will not see it.
    Proxy,
    /// The port loads whatever is in `<game folder>/mods` by itself (Darner, whose `darner.exe` sits beside the game exe).
    ModsFolder,
}

/// `port` is the short name of the game port in use.
pub(crate) fn host_for(port: Option<&str>) -> Host {
    if port == Some("darner") { Host::ModsFolder } else { Host::Proxy }
}

/// The plugin DLL of every switched-on mod: where the pack keeps it, and the game-relative path the plan installs it at
/// (`.asi` files are DLLs under another name), in Sequence order.
fn plugin_files(mods: &[PlanMod], plan: &Plan) -> Vec<(PathBuf, String)> {
    let placed: HashMap<&PathBuf, &str> = plan.files.iter().map(|f| (&f.src, f.dest.as_str())).collect();
    let by_ident: HashMap<&str, &PlanMod> = mods.iter().map(|m| (m.ident.as_str(), m)).collect();
    let mut out = Vec::new();
    for m in plan.order.iter().filter_map(|i| by_ident.get(i.as_str())) {
        let Ok(text) = std::fs::read_to_string(m.staged.join("pack.json")) else { continue };
        let Ok(manifest) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
        for file in manifest["entry"].as_array().into_iter().flatten().filter_map(|e| e["file"].as_str()).filter(|f| [".dll", ".asi"].iter().any(|e| f.to_ascii_lowercase().ends_with(e))) {
            let src = m.staged.join(file);
            if let Some(dest) = placed.get(&src) {
                out.push((src.clone(), (*dest).to_owned()));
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
    /// Another `xinput1_4.dll` (usually another mod loader, such as VISE) is in the game folder; it is left alone and plugins will not load.
    Foreign,
    Place(PlanMod),
    /// The port's exe is not in the game folder (larp runs from its own package), so the proxy has to go beside that exe, where the
    /// Ledger of the game folder does not reach. `list` is game-relative, as in `plugins.list`.
    Runner(Vec<String>),
}

/// `plan` is the plan of the switched-on mods without the loader.
/// `runner` is the folder of the exe that runs the game.
pub(crate) fn decide(root: &Path, game: &Path, runner: &Path, mods: &[PlanMod], plan: &Plan, loader: &[u8], host: Host) -> Res<LoaderPlan> {
    let files = plugin_files(mods, plan);
    if files.is_empty() {
        return Ok(LoaderPlan::NotNeeded);
    }
    if host == Host::ModsFolder {
        return mods_folder(root, &files);
    }
    let list: Vec<String> = files.into_iter().map(|(_, dest)| dest).collect();
    if loader.is_empty() {
        return Ok(LoaderPlan::NotNeeded);
    }
    if let Ok(existing) = std::fs::read(runner.join(FILE))
        && digest(&existing) != digest(loader)
    {
        return Ok(LoaderPlan::Foreign);
    }
    if runner != game {
        return Ok(LoaderPlan::Runner(list));
    }
    let staged = root.join("loader");
    std::fs::create_dir_all(&staged)?;
    let file = staged.join(FILE);
    if std::fs::read(&file).map_or(true, |b| digest(&b) != digest(loader)) {
        std::fs::write(&file, loader)?;
    }
    std::fs::write(staged.join(LIST), format!("base={}\n{}", game.display(), list.join("\n")))?;
    let rule = |src: &str, dest: &str| -> Res<PlaceRule> { Ok(PlaceRule { src: SafePath::parse(src)?, dest: Some(SafePath::parse(dest)?), dest_dir: false }) };
    Ok(LoaderPlan::Place(PlanMod {
        ident: LOADER_IDENT.to_owned(),
        rev: env!("CARGO_PKG_VERSION").to_owned(),
        staged,
        place: vec![rule(FILE, FILE)?, rule(LIST, &format!("horizon/{LIST}"))?],
        needs: vec![],
    }))
}

/// Copies the entry DLLs into a folder of ours and places them in `mods/`. Two plugins with the same file name keep both, the
/// second one as `2-name.dll`. shortcut: only the entry files are copied, so a helper DLL a plugin keeps beside its entry is
/// not found there; plugins for this port should be one file, or link their helpers statically.
fn mods_folder(root: &Path, files: &[(PathBuf, String)]) -> Res<LoaderPlan> {
    let staged = root.join("loader-mods");
    let _ = std::fs::remove_dir_all(&staged);
    std::fs::create_dir_all(&staged)?;
    let mut place = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (src, _) in files {
        let base = src.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let mut name = base.clone();
        let mut n = 2;
        while !seen.insert(name.to_ascii_lowercase()) {
            name = format!("{n}-{base}");
            n += 1;
        }
        std::fs::copy(src, staged.join(&name))?;
        place.push(PlaceRule { src: SafePath::parse(&name)?, dest: Some(SafePath::parse(&format!("mods/{name}"))?), dest_dir: false });
    }
    Ok(LoaderPlan::Place(PlanMod { ident: LOADER_IDENT.to_owned(), rev: env!("CARGO_PKG_VERSION").to_owned(), staged, place, needs: vec![] }))
}

const RUNNER_KEY: &str = "plugins.runner";

/// The folder of the exe that runs the game: the port's own folder when a launcher is set (larp's `bin`, found from the script
/// its PowerShell launcher runs), otherwise the game's own.
fn runner_dir(launcher: &super::launcher::Launcher, game: &Path) -> PathBuf {
    let exe = Path::new(&launcher.exe);
    if launcher.exe.is_empty() {
        return game.to_path_buf();
    }
    let shell = exe.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).is_some_and(|n| ["powershell.exe", "pwsh.exe", "cmd.exe"].contains(&n.as_str()));
    let from_script = shell
        .then(|| super::launcher::split_args(&launcher.args).into_iter().find(|a| [".ps1", ".cmd", ".bat"].iter().any(|e| a.to_ascii_lowercase().ends_with(e))))
        .flatten()
        .and_then(|s| Path::new(&s).parent().map(Path::to_path_buf))
        .filter(|d| d.is_dir());
    from_script.or_else(|| exe.parent().map(Path::to_path_buf)).unwrap_or_else(|| game.to_path_buf())
}

impl Backend {
    /// Takes our proxy and list back out of the port folder they were put in (the game folder is the Ledger's, not ours).
    pub(crate) fn runner_proxy_remove(&self) {
        let Some(dir) = self.kv_json::<String>(RUNNER_KEY).filter(|d| !d.is_empty()).map(PathBuf::from) else { return };
        if std::fs::read(dir.join(FILE)).is_ok_and(|b| digest(&b) == digest(LOADER)) {
            let _ = std::fs::remove_file(dir.join(FILE));
        }
        let _ = std::fs::remove_file(dir.join("horizon").join(LIST));
        let _ = self.set_kv_json(RUNNER_KEY, &String::new());
    }

    fn runner_proxy_put(&self, dir: &Path, game: &Path, list: &[String]) -> Res<()> {
        std::fs::create_dir_all(dir.join("horizon"))?;
        if std::fs::read(dir.join(FILE)).map_or(true, |b| digest(&b) != digest(LOADER)) {
            std::fs::write(dir.join(FILE), LOADER)?;
        }
        std::fs::write(dir.join("horizon").join(LIST), format!("base={}\n{}", game.display(), list.join("\n")))?;
        self.set_kv_json(RUNNER_KEY, &dir.display().to_string())
    }

    /// The loader as one more thing to apply, or what to tell the person. `mods` is the Safe-trial-filtered list.
    pub(crate) fn loader_for(&self, game: &Path, mods: &[PlanMod]) -> Res<Option<PlanMod>> {
        let plan = hz_apply::plan(mods)?;
        let runner = runner_dir(&self.launcher_get(), game);
        let decided = decide(&self.dirs.root, game, &runner, mods, &plan, LOADER, host_for(self.active_port().as_deref()))?;
        if !matches!(decided, LoaderPlan::Runner(_)) {
            self.runner_proxy_remove();
        }
        match decided {
            LoaderPlan::Runner(list) => {
                self.runner_proxy_remove();
                self.runner_proxy_put(&runner, game, &list)?;
                Ok(None)
            }
            LoaderPlan::Place(m) => Ok(Some(m)),
            LoaderPlan::Foreign => {
                self.notice("loader", "Another xinput1_4.dll (probably another mod loader) is in the game folder, so HorizonMods left it alone and its plugins will not load. Remove that file (or the mod loader it belongs to) and launch again.");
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
        assert!(matches!(decide(&root, &game, &game, &only_cfg, &plan_of(&only_cfg), b"L", Host::Proxy).unwrap(), LoaderPlan::NotNeeded));
        let both = [two.clone(), one.clone()];
        assert!(matches!(decide(&root, &game, &game, &both, &plan_of(&both), b"", Host::Proxy).unwrap(), LoaderPlan::NotNeeded));

        let LoaderPlan::Place(m) = decide(&root, &game, &game, &both, &plan_of(&both), b"L", Host::Proxy).unwrap() else { panic!("loader expected") };
        assert_eq!(std::fs::read(m.staged.join(FILE)).unwrap(), b"L");
        // entries only (not the helper dep.dll), in the order of the Sequence
        assert_eq!(std::fs::read_to_string(m.staged.join(LIST)).unwrap(), format!("base={}\nhorizon/plugins/two.asi\nhorizon/plugins/ann/one/one.dll", game.display()));

        // our own file left by the previous launch is fine; someone else's is not
        std::fs::write(game.join(FILE), b"L").unwrap();
        assert!(matches!(decide(&root, &game, &game, &both, &plan_of(&both), b"L", Host::Proxy).unwrap(), LoaderPlan::Place(_)));
        std::fs::write(game.join(FILE), b"theirs").unwrap();
        assert!(matches!(decide(&root, &game, &game, &both, &plan_of(&both), b"L", Host::Proxy).unwrap(), LoaderPlan::Foreign));
    }

    #[test]
    fn darner_gets_the_plugins_in_its_mods_folder_and_no_proxy_dll() {
        let t = tempfile::tempdir().unwrap();
        let (root, game) = (t.path().join("root"), t.path().join("game"));
        std::fs::create_dir_all(&game).unwrap();
        let one = staged(t.path(), "one", PackFolder::new("ann/one", "1.0.0").file("p.dll", b"1").place("p.dll", Some("game:/horizon/plugins/ann/p.dll")).plugin("p.dll"));
        let two = staged(t.path(), "two", PackFolder::new("bob/two", "1.0.0").file("p.dll", b"2").place("p.dll", Some("game:/horizon/plugins/bob/p.dll")).plugin("p.dll"));
        let mods = [one, two];
        let plan = hz_apply::plan(&mods).unwrap();
        // the proxy is not needed, so an empty loader does not matter, and somebody else's xinput1_4.dll is left alone
        std::fs::write(game.join(FILE), b"theirs").unwrap();
        let LoaderPlan::Place(m) = decide(&root, &game, &game, &mods, &plan, b"", Host::ModsFolder).unwrap() else { panic!("plugins expected") };
        let dests: Vec<String> = m.place.iter().map(|p| p.dest.as_ref().unwrap().as_str().to_owned()).collect();
        assert_eq!(dests, ["mods/p.dll", "mods/2-p.dll"]);
        assert_eq!(std::fs::read(m.staged.join("p.dll")).unwrap(), b"1");
        assert_eq!(std::fs::read(m.staged.join("2-p.dll")).unwrap(), b"2");
        // a port that runs from a folder of its own gets the proxy there, outside the game folder
        let runner = t.path().join("larp/bin");
        let both = [mods[0].clone(), mods[1].clone()];
        assert!(matches!(decide(&root, &game, &runner, &both, &hz_apply::plan(&both).unwrap(), b"L", Host::Proxy).unwrap(), LoaderPlan::Runner(l) if l == ["horizon/plugins/ann/p.dll", "horizon/plugins/bob/p.dll"]));
        assert_eq!(host_for(Some("darner")), Host::ModsFolder);
        assert_eq!(host_for(Some("larp")), Host::Proxy);
        assert_eq!(host_for(None), Host::Proxy);
    }
}
