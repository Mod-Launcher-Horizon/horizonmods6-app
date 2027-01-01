//! Puts the plugin loader (an `xinput1_4.dll`, see the `hz-loader` crate) into the game folder together with the mods, so the
//! plugin DLLs of the switched-on mods are loaded when the game starts. It is applied and undone like a mod: the Ledger knows
//! both files, so stock launch and reset remove them. `horizon/plugins.list` names the DLLs (the `entry` files of the plugin
//! packs, wherever their `place` rules put them) in the person's Sequence order.
//!
//! The game ports run the game inside their own process and load XInput from their own folder first, so an `xinput1_4.dll` there is how a mod loader (this one) gets in; a `version.dll` is never looked at.
use super::launcher::Launcher;
use super::{Backend, Res};
use crate::error::invalid;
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

/// The endings of Windows plugins (`.asi` files are DLLs under another name): what our loader takes, and a core that names none.
pub(crate) const WINDOWS_PLUGINS: [&str; 2] = ["dll", "asi"];

/// A plugin library of a switched-on mod and the game-relative path the plan installs it at.
pub(crate) struct PluginFile {
    pub ident: String,
    pub dest: String,
}

impl PluginFile {
    pub(crate) fn is_one_of<S: AsRef<str>>(&self, endings: &[S]) -> bool {
        self.dest.rsplit_once('.').is_some_and(|(_, e)| endings.iter().any(|t| e.eq_ignore_ascii_case(t.as_ref())))
    }
}

/// The plugin libraries of the switched-on mods, for Windows and Linux alike, in Sequence order.
pub(crate) fn plugin_files(mods: &[PlanMod], plan: &Plan) -> Vec<PluginFile> {
    let placed: HashMap<&PathBuf, &str> = plan.files.iter().map(|f| (&f.src, f.dest.as_str())).collect();
    let by_ident: HashMap<&str, &PlanMod> = mods.iter().map(|m| (m.ident.as_str(), m)).collect();
    let mut out = Vec::new();
    for m in plan.order.iter().filter_map(|i| by_ident.get(i.as_str())) {
        let Ok(text) = std::fs::read_to_string(m.staged.join("pack.json")) else { continue };
        let Ok(manifest) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
        for file in manifest["entry"].as_array().into_iter().flatten().filter_map(|e| e["file"].as_str()).filter(|f| [".dll", ".asi", ".so"].iter().any(|e| f.to_ascii_lowercase().ends_with(e))) {
            let src = m.staged.join(file);
            if let Some(dest) = placed.get(&src) {
                out.push(PluginFile { ident: m.ident.clone(), dest: (*dest).to_owned() });
            }
        }
    }
    out
}

/// What to do about the loader for this launch.
#[derive(Debug)]
pub(crate) enum LoaderPlan {
    /// No plugin DLL is switched on.
    NotNeeded,
    /// This build does not carry the loader (it is built on Windows only).
    Missing,
    /// Another `xinput1_4.dll` (another mod loader) is in the game folder; it is left alone and plugins will not load.
    Foreign,
    Place(PlanMod),
    /// The port's exe is not in the game folder (larp runs from its own package), so the proxy has to go beside that exe, where the
    /// Ledger of the game folder does not reach. `list` is game-relative, as in `plugins.list`.
    Runner(Vec<String>),
}

/// `plan` is the plan of the switched-on mods without the loader.
/// `runner` is the folder of the exe that runs the game.
pub(crate) fn decide(root: &Path, game: &Path, runner: &Path, mods: &[PlanMod], plan: &Plan, loader: &[u8], placed: &[String]) -> Res<LoaderPlan> {
    let files: Vec<_> = plugin_files(mods, plan).into_iter().filter(|f| f.is_one_of(&WINDOWS_PLUGINS)).collect();
    if files.is_empty() {
        return Ok(LoaderPlan::NotNeeded);
    }
    if loader.is_empty() {
        return Ok(LoaderPlan::Missing);
    }
    let list: Vec<String> = files.into_iter().map(|f| f.dest).collect();
    if let Ok(existing) = std::fs::read(runner.join(FILE))
        && digest(&existing) != digest(loader)
        && !placed.contains(&digest(&existing))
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

/// The plugins the loader was given for a launch, and where it writes how that went.
pub(crate) struct Asked {
    log: PathBuf,
    /// How long the log was before the launch: what comes after is about this one.
    from: u64,
    files: Vec<PluginFile>,
}

/// Why Windows did not load a plugin, for the person who uses it.
fn why(error: &str) -> String {
    match error {
        "5" | "225" => "Windows or a virus scanner blocked it".to_owned(),
        "126" => "it or a file it needs is missing, often the Microsoft Visual C++ Redistributable".to_owned(),
        "127" => "it does not fit the version of another file it needs".to_owned(),
        "193" => "it is damaged or not made for 64-bit Windows".to_owned(),
        "1114" => "it stopped with an error while it started".to_owned(),
        other => format!("Windows error {other}"),
    }
}

/// The mods whose plugin the loader says it could not load, with the reason.
fn not_loaded<'a>(log: &str, files: &'a [PluginFile]) -> Vec<(&'a str, String)> {
    log.lines()
        .filter_map(|l| l.strip_prefix("failed")?.trim_start().strip_suffix(')')?.rsplit_once(" (error "))
        .filter_map(|(dest, error)| files.iter().find(|f| f.dest == dest).map(|f| (f.ident.as_str(), why(error))))
        .collect()
}

const RUNNER_KEY: &str = "plugins.runner";
/// Hashes of every loader this copy has placed: an update changes the file, and the old one must still count as ours.
const PLACED_KEY: &str = "plugins.placed";

/// The folder of the exe that runs the game: the port's own folder when a launcher is set (for a core or a CNF port the folder of
/// its engine, whatever starts it), otherwise the game's own.
fn runner_dir(launcher: &Launcher, core: Option<&super::core_api::Core>, game: &Path) -> PathBuf {
    if let Some(dir) = core.and_then(|c| c.engine.parent()) {
        return dir.to_path_buf();
    }
    launcher.started().and_then(|f| super::cnf::engine_dir(&f).or_else(|| f.parent().map(Path::to_path_buf))).unwrap_or_else(|| game.to_path_buf())
}

impl Backend {
    /// The plugin loader's own log, in the game folder and beside the port, once it is longer than `over` bytes. The loader only
    /// ever adds to it. The folders go too when nothing else is in them.
    pub(crate) fn remove_loader_logs(&self, over: u64) {
        let runner = self.kv_json::<String>(RUNNER_KEY).filter(|d| !d.is_empty()).map(PathBuf::from);
        for root in self.active_install().ok().map(|i| i.raw.root).into_iter().chain(runner) {
            let logs = root.join("horizon").join("logs");
            let log = logs.join("loader.log");
            if std::fs::symlink_metadata(&log).is_ok_and(|m| m.is_file() && m.len() > over) && std::fs::remove_file(&log).is_ok() {
                let _ = std::fs::remove_dir(&logs);
                let _ = std::fs::remove_dir(root.join("horizon"));
            }
        }
    }

    /// Takes our proxy and list back out of the port folder they were put in (the game folder is the Ledger's, not ours). The folder
    /// stays remembered until the proxy is really gone (a running game holds it open), so the next call tries again.
    pub(crate) fn runner_proxy_remove(&self) {
        let Some(dir) = self.kv_json::<String>(RUNNER_KEY).filter(|d| !d.is_empty()).map(PathBuf::from) else { return };
        let placed = self.placed_loaders();
        // this version's loader, or one an older version placed
        let ours = || std::fs::read(dir.join(FILE)).is_ok_and(|b| digest(&b) == digest(LOADER) || placed.contains(&digest(&b)));
        if ours() {
            let _ = std::fs::remove_file(dir.join(FILE));
        }
        let _ = std::fs::remove_file(dir.join("horizon").join(LIST));
        if !ours() {
            let _ = self.set_kv_json(RUNNER_KEY, &String::new());
        }
    }

    /// The proxy only goes beside a program HorizonMods installed (under `<data>/ports`) or a game port it registered, never beside a
    /// launcher the person picked themselves: that would leave a DLL of ours in someone else's program folder. A CNF engine is a game
    /// port wherever it stands, so it counts as one.
    fn proxy_may_go_beside(&self, launcher: &Launcher, runner: &Path) -> bool {
        let ports = self.dirs.root.join("ports").canonicalize().ok();
        let installed_here = runner.canonicalize().ok().zip(ports).is_some_and(|(dir, ports)| dir.starts_with(&ports) && dir != ports);
        installed_here || runner.join(super::cnf::ENGINE).is_file() || self.port_list().iter().any(|p| !p.exe.is_empty() && p.exe == launcher.exe && p.args == launcher.args)
    }

    fn placed_loaders(&self) -> Vec<String> {
        self.kv_json(PLACED_KEY).unwrap_or_default()
    }

    /// Before the file is written, so a write that half succeeds never leaves a loader we do not recognise.
    fn remember_loader(&self) -> Res<()> {
        let (mut placed, now) = (self.placed_loaders(), digest(LOADER));
        if !placed.contains(&now) {
            placed.push(now);
            self.set_kv_json(PLACED_KEY, &placed)?;
        }
        Ok(())
    }

    fn runner_proxy_put(&self, dir: &Path, game: &Path, list: &[String]) -> Res<()> {
        std::fs::create_dir_all(dir.join("horizon"))?;
        if std::fs::read(dir.join(FILE)).map_or(true, |b| digest(&b) != digest(LOADER)) {
            std::fs::write(dir.join(FILE), LOADER)?;
        }
        std::fs::write(dir.join("horizon").join(LIST), format!("base={}\n{}", game.display(), list.join("\n")))?;
        self.set_kv_json(RUNNER_KEY, &dir.display().to_string())
    }

    /// Tells the person which plugins the loader could not load in the launch that just ended; otherwise only its log would say so.
    pub(crate) fn loader_tell(&self) {
        use std::io::{Read, Seek};
        let Some(asked) = super::lock(&self.launch).loader.take() else { return };
        let mut text = Vec::new();
        let read = std::fs::File::open(&asked.log).and_then(|mut f| {
            f.seek(std::io::SeekFrom::Start(asked.from))?;
            f.take(1 << 20).read_to_end(&mut text)
        });
        if read.is_err() {
            return; // no log: the loader did not run
        }
        for (ident, why) in not_loaded(&String::from_utf8_lossy(&text), &asked.files) {
            self.notice("loader", &format!("The plugin of {ident} was not loaded, so that mod may not have worked: {why}."));
        }
    }

    /// The loader as one more thing to apply, or what to tell the person. `mods` is the Safe-trial-filtered list. `core` is the
    /// one that runs the game: when it loads plugins itself, nothing of ours goes in.
    pub(crate) fn loader_for(&self, game: &Path, core: Option<&super::core_api::Core>, mods: &[PlanMod]) -> Res<Option<PlanMod>> {
        if core.is_some_and(|c| c.plugins) {
            self.runner_proxy_remove();
            return Ok(None);
        }
        let plan = hz_apply::plan_in(game, mods)?;
        let launcher = self.launcher_get();
        let runner = runner_dir(&launcher, core, game);
        let decided = decide(&self.dirs.root, game, &runner, mods, &plan, LOADER, &self.placed_loaders())?;
        if !matches!(decided, LoaderPlan::Runner(_)) {
            self.runner_proxy_remove();
        }
        if matches!(decided, LoaderPlan::Runner(_) | LoaderPlan::Place(_)) {
            self.remember_loader()?;
            let log = runner.join("horizon").join("logs").join("loader.log");
            let files = plugin_files(mods, &plan).into_iter().filter(|f| f.is_one_of(&WINDOWS_PLUGINS)).collect();
            super::lock(&self.launch).loader = Some(Asked { from: std::fs::metadata(&log).map_or(0, |m| m.len()), log, files });
        }
        match decided {
            LoaderPlan::Runner(list) => {
                self.runner_proxy_remove();
                if !self.proxy_may_go_beside(&launcher, &runner) {
                    let name = Path::new(&launcher.exe).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| launcher.exe.clone());
                    return Err(invalid(format!("Plugin mods need the HorizonMods plugin loader beside the program that runs the game, and HorizonMods only puts it beside the game or a game port installed in Settings > Game ports, not beside a launcher you chose yourself ({name}). Switch the plugin mods off, install the port in Settings > Game ports, or remove the launcher in Settings.")));
                }
                self.runner_proxy_put(&runner, game, &list)?;
                Ok(None)
            }
            LoaderPlan::Place(m) => Ok(Some(m)),
            LoaderPlan::Foreign => {
                self.notice("loader", &format!("Another xinput1_4.dll (probably another mod loader) is in {}, so HorizonMods left it alone and its plugins will not load. Remove that file (or the mod loader it belongs to) and launch again.", runner.display()));
                Ok(None)
            }
            LoaderPlan::Missing => {
                self.notice("loader", "Plugin mods made for Windows (.dll and .asi) are switched on, but this version of HorizonMods has no plugin loader for them, so they will not load. The other mods are in place.");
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
        assert!(matches!(decide(&root, &game, &game, &only_cfg, &plan_of(&only_cfg), b"L", &[]).unwrap(), LoaderPlan::NotNeeded));
        let both = [two.clone(), one.clone()];
        assert!(matches!(decide(&root, &game, &game, &both, &plan_of(&both), b"", &[]).unwrap(), LoaderPlan::Missing));

        let LoaderPlan::Place(m) = decide(&root, &game, &game, &both, &plan_of(&both), b"L", &[]).unwrap() else { panic!("loader expected") };
        assert_eq!(std::fs::read(m.staged.join(FILE)).unwrap(), b"L");
        // entries only (not the helper dep.dll), in the order of the Sequence
        assert_eq!(std::fs::read_to_string(m.staged.join(LIST)).unwrap(), format!("base={}\nhorizon/plugins/two.asi\nhorizon/plugins/ann/one/one.dll", game.display()));

        // our own file left by the previous launch is fine; someone else's is not
        std::fs::write(game.join(FILE), b"L").unwrap();
        assert!(matches!(decide(&root, &game, &game, &both, &plan_of(&both), b"L", &[]).unwrap(), LoaderPlan::Place(_)));
        std::fs::write(game.join(FILE), b"theirs").unwrap();
        assert!(matches!(decide(&root, &game, &game, &both, &plan_of(&both), b"L", &[]).unwrap(), LoaderPlan::Foreign));
    }

    #[test]
    fn a_port_that_runs_from_its_own_folder_gets_the_proxy_there() {
        let t = tempfile::tempdir().unwrap();
        let (root, game) = (t.path().join("root"), t.path().join("game"));
        std::fs::create_dir_all(&game).unwrap();
        let one = staged(t.path(), "one", PackFolder::new("ann/one", "1.0.0").file("p.dll", b"1").place("p.dll", Some("game:/horizon/plugins/ann/p.dll")).plugin("p.dll"));
        let two = staged(t.path(), "two", PackFolder::new("bob/two", "1.0.0").file("p.dll", b"2").place("p.dll", Some("game:/horizon/plugins/bob/p.dll")).plugin("p.dll"));
        let mods = [one, two];
        // a port that runs from a folder of its own gets the proxy there, outside the game folder
        let runner = t.path().join("larp/bin");
        let both = [mods[0].clone(), mods[1].clone()];
        assert!(matches!(decide(&root, &game, &runner, &both, &hz_apply::plan(&both).unwrap(), b"L", &[]).unwrap(), LoaderPlan::Runner(l) if l == ["horizon/plugins/ann/p.dll", "horizon/plugins/bob/p.dll"]));
    }
}
