//! Game detection, build identification against the Atlas, and the running-game probe.
use super::dto::{AtlasState, GameInstall, GameStatus};
use super::{Backend, Res, lock};
use crate::error::{invalid, not_found};
use hz_apply::{Deployer, LedgerState, PlanMod, RunningProbe};
use hz_atlas::{Atlas, AtlasBuild, Freshness};
use hz_locate::ExeIdentity;
use hz_pack::manifest::EntryKind;
use base64::{Engine, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use std::sync::atomic::Ordering;

#[derive(Debug, Clone)]
pub struct Install {
    pub dto: GameInstall,
    pub raw: hz_locate::GameInstall,
    pub vault_id: i64,
    pub identity: Option<ExeIdentity>,
}

#[derive(Default)]
pub struct GameCache {
    pub installs: Vec<Install>,
    pub active: Option<String>,
    atlas: Option<(Atlas, Freshness)>,
    /// True once the Atlas was fetched and verified in this session (as opposed to read from disk).
    atlas_live: bool,
    atlas_disk_checked: bool,
}

pub struct RunningGame {
    procs: Arc<dyn hz_locate::ProcessList + Send + Sync>,
    exe: String,
    /// The program of the chosen core or CNF port that runs the game inside its own process.
    engine: Option<String>,
}

impl RunningProbe for RunningGame {
    fn is_running(&self) -> bool {
        hz_locate::is_game_running(self.procs.as_ref(), &self.exe) || self.engine.as_ref().is_some_and(|e| hz_locate::is_game_running(self.procs.as_ref(), e))
    }
}

fn identified<'a>(a: &'a Atlas, active: Option<&Install>) -> Option<&'a AtlasBuild> {
    let id = active?.identity.as_ref()?;
    hz_atlas::identify(a, &id.version, &id.sha256)
}

pub(crate) fn install_id(store: &str, root: &str) -> String {
    let h = Sha256::digest(root.as_bytes());
    format!("{store}-{}", hex::encode(&h[..4]))
}

impl Backend {
    pub(crate) fn running_probe(&self) -> RunningGame {
        // The running check follows the chosen install, since the player may have picked an exe with any name.
        let exe = {
            let gc = lock(&self.game);
            gc.installs.iter().find(|i| Some(&i.dto.id) == gc.active.as_ref()).and_then(|i| i.raw.exe.file_name().map(|n| n.to_string_lossy().into_owned()))
        };
        let launcher = self.launcher_get();
        let engine = super::core_api::of(&launcher).map(|c| c.engine_name()).or_else(|| super::cnf::is_cnf(&launcher).then(|| super::cnf::ENGINE.to_owned()));
        RunningGame { procs: Arc::clone(&self.deps.procs), exe: exe.unwrap_or_else(|| self.spec.exe_name.clone()), engine }
    }

    pub fn is_game_running(&self) -> bool {
        self.running_probe().is_running()
    }

    pub(crate) fn require_game_stopped(&self) -> Res<()> {
        if self.is_game_running() { Err(invalid("Close the game before changing mods.")) } else { Ok(()) }
    }

    pub(crate) fn active_install(&self) -> Res<Install> {
        let gc = lock(&self.game);
        gc.installs
            .iter()
            .find(|i| Some(&i.dto.id) == gc.active.as_ref())
            .cloned()
            .ok_or_else(|| not_found("No game found. Open Settings and rescan, or finish setup."))
    }

    /// Re-reads the Atlas from disk the first time it is needed, so offline starts still know the builds.
    fn ensure_atlas_loaded(&self) {
        let mut gc = lock(&self.game);
        if gc.atlas.is_some() || gc.atlas_disk_checked {
            return;
        }
        gc.atlas_disk_checked = true;
        if let Ok(Some(c)) = hz_atlas::load(&self.dirs.atlas, &self.deps.verifier, self.deps.clock.as_ref()) {
            gc.atlas = Some((c.atlas, c.freshness));
        }
    }

    /// Fetches the signed Atlas; a bad signature is refused and the cached copy stays in use.
    pub fn refresh_atlas(&self) -> Res<()> {
        let raw = self.gateway_get_text("atlas");
        let result = raw.and_then(|raw| hz_atlas::store(&self.dirs.atlas, &raw, &self.deps.verifier, self.deps.clock.as_ref()));
        if let Ok(atlas) = &result {
            let mut gc = lock(&self.game);
            gc.atlas = Some((atlas.clone(), Freshness::Fresh));
            gc.atlas_live = true;
        }
        self.ensure_atlas_loaded();
        result.map(|_| ())
    }

    pub fn rescan(&self) -> Res<GameStatus> {
        let mut found = hz_locate::find_installs(self.deps.probe.as_ref(), &self.spec);
        // Folders the player picked by hand live in the vault; keep them while the executable is still there.
        // One that a store lists too is that store's, and the player's again once the store forgets it.
        let picked: std::collections::HashMap<String, String> = self.kv_json("game.manual_exes").unwrap_or_default();
        let manual: Vec<_> = self.vault().games()?.into_iter().filter(|g| g.store == "manual" || picked.contains_key(&g.root)).collect();
        for g in &manual {
            // a store may write the path in other letters: the one listed here stays, its mods are recorded under it
            let real = std::path::Path::new(&g.root).canonicalize().ok();
            if let Some(f) = real.and_then(|real| found.iter_mut().find(|f| f.root.canonicalize().is_ok_and(|r| r == real)))
                && let Some(exe) = f.exe.file_name().map(std::path::PathBuf::from)
            {
                f.root = std::path::PathBuf::from(&g.root);
                f.exe = f.root.join(exe);
            }
        }
        for g in manual {
            let root = std::path::PathBuf::from(&g.root);
            let mut exe = root.join(self.manual_exe(&g.root));
            if !self.deps.probe.is_file(&exe) {
                // The player renamed the exe since last time: find it again by its bytes.
                if let Some(p) = hz_locate::detect::find_exe(&root, &self.known_exes()) { exe = p }
            }
            if self.deps.probe.is_file(&exe) && !found.iter().any(|f| f.root == root) {
                found.push(hz_locate::GameInstall { store: hz_locate::Store::Manual, root, exe });
            }
        }

        for g in &found {
            let _ = self.follow_moved_game(&g.root, &format!("{:?}", g.store).to_lowercase());
        }
        let mut installs = Vec::new();
        for g in found {
            let identity = hz_locate::identify_exe(&g.exe).ok();
            let store = format!("{:?}", g.store).to_lowercase();
            let root = g.root.display().to_string();
            let build = identity.as_ref().map(|i| i.version.clone());
            let listed = self.vault().games()?.into_iter().find(|x| x.root == root);
            if let Some(row) = listed.filter(|row| row.store != store) {
                self.move_game_row(&row, &root, &store)?;
            }
            let vault_id = {
                let v = self.vault();
                match v.games()?.into_iter().find(|x| x.root == root) {
                    Some(row) => {
                        v.set_game_build(row.id, build.as_deref())?;
                        row.id
                    }
                    None => v.add_game(&root, &store, build.as_deref())?.id,
                }
            };
            // Store builds of the game often have no icon in the exe; their folder holds square logo PNGs instead.
            let icon = hz_locate::exe_icon_png(&g.exe)
                .or_else(|| hz_locate::detect::find_icon(&g.root).and_then(|p| std::fs::read(p).ok()))
                .map(|b| format!("data:image/png;base64,{}", STANDARD.encode(b)));
            let console_build = super::apply::is_console_build(&g.exe);
            let dto = GameInstall { id: install_id(&store, &root), store, path: root, build, icon, console_build, needs_launcher: console_build || self.deps.spawner.can_start(&g.exe).is_err() };
            installs.push(Install { dto, raw: g, vault_id, identity });
        }
        {
            let mut gc = lock(&self.game);
            let wanted = self.kv("game.active");
            gc.active = installs
                .iter()
                .find(|i| Some(&i.dto.id) == wanted.as_ref())
                .or(installs.first())
                .map(|i| i.dto.id.clone());
            gc.installs = installs;
        }
        self.tell_switched_game();
        let s = self.game_status();
        self.emit("game", &s);
        Ok(s)
    }

    /// The game in use is gone (an unplugged drive, say) and another one took its place: say so, once.
    fn tell_switched_game(&self) {
        const TOLD: &str = "game.missing_told";
        let wanted = self.kv("game.active").unwrap_or_default();
        let now = self.active_install().ok().filter(|i| i.dto.id != wanted);
        let told = self.kv(TOLD).unwrap_or_default();
        let (Some(now), false) = (now, wanted.is_empty()) else {
            if !told.is_empty() {
                let _ = self.set_kv(TOLD, "");
            }
            return;
        };
        if told != wanted {
            let _ = self.set_kv(TOLD, &wanted);
            let was = self.vault().games().unwrap_or_default().into_iter().find(|g| install_id(&g.store, &g.root) == wanted).map_or_else(|| "The game folder you chose".to_owned(), |g| g.root);
            self.notice("game", &format!("{was} is not there now, so HorizonMods uses the game in {}. The mods and loadouts of the other folder are kept for when it is back.", now.dto.path));
        }
    }

    fn manual_exe(&self, root: &str) -> String {
        let map: std::collections::HashMap<String, String> = self.kv_json("game.manual_exes").unwrap_or_default();
        map.get(root).cloned().unwrap_or_else(|| self.spec.exe_name.clone())
    }

    /// Whether the game left this folder for good. On a drive that is not there now it may come back.
    pub(crate) fn game_is_gone(&self, root: &std::path::Path) -> bool {
        // elsewhere than on Windows a drive is a folder among others, so the folder around the game has to be there
        let around = if cfg!(windows) { root.ancestors().last() } else { root.parent() };
        around.is_some_and(std::path::Path::is_dir)
            && !self.deps.probe.is_file(&root.join(self.manual_exe(&root.display().to_string())))
            && hz_locate::detect::find_exe(root, &self.known_exes()).is_none()
    }

    fn known_exes(&self) -> [&str; 1] {
        [self.spec.exe_name.as_str()]
    }

    /// The game's banner image as a data URL, found by PNG header in the active install's folder.
    pub fn game_hero(&self) -> Option<String> {
        let root = { let gc = lock(&self.game); gc.installs.iter().find(|i| Some(&i.dto.id) == gc.active.as_ref())?.dto.path.clone() };
        let bytes = std::fs::read(hz_locate::detect::find_hero(std::path::Path::new(&root))?).ok()?;
        Some(format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
    }

    /// The player picked the game's folder (the exe is found by content, any name) or the .exe itself. Remember it and make it active.
    pub fn add_game_folder(&self, picked: &str) -> Res<GameStatus> {
        let given = std::path::Path::new(picked);
        // the folder the game's folder is in will do, when there is one game in it
        let below = if given.is_dir() && hz_locate::detect::find_exe(given, &self.known_exes()).is_none() && !self.deps.probe.is_file(&given.join(&self.spec.exe_name)) {
            hz_locate::detect::find_below(given, &self.known_exes())
        } else {
            Vec::new()
        };
        if below.len() > 1 {
            let list: Vec<_> = below.iter().map(|d| d.display().to_string()).collect();
            return Err(invalid(format!("There is more than one game in that folder. Pick one of these: {}", list.join(", "))));
        }
        let given = below.first().map_or(given, |d| d.as_path());
        let detected = if given.is_dir() { hz_locate::detect::find_exe(given, &self.known_exes()) } else { None };
        let (root, exe_name) = if let Some(p) = detected {
            (given, p.file_name().map_or_else(|| self.spec.exe_name.clone(), |n| n.to_string_lossy().into_owned()))
        } else if given.is_file() {
            if !given.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
                return Err(invalid("Pick the game's .exe file."));
            }
            // Mods and the plugin loader would go beside it, so a launcher, an installer or a crash reporter must not pass.
            let known = given.file_name().is_some_and(|n| n.eq_ignore_ascii_case(self.spec.exe_name.as_str()));
            if !known && !hz_locate::detect::is_game_exe(given, &self.known_exes()) {
                return Err(invalid("That program does not look like the game (it is too small, or not from the game's publisher). Pick the game's folder and HorizonMods finds the right file."));
            }
            (given.parent().unwrap_or(given), given.file_name().map_or_else(|| self.spec.exe_name.clone(), |n| n.to_string_lossy().into_owned()))
        } else {
            (given, self.spec.exe_name.clone())
        };
        // one game has one path: under a second one, through a link, it would get a second record of the same files, and each would
        // take the other's mods for originals (Windows gives such paths a prefix that programs do not expect)
        let real = if cfg!(windows) { None } else { root.canonicalize().ok() };
        let listed = real.as_ref().and_then(|r| lock(&self.game).installs.iter().map(|i| std::path::PathBuf::from(&i.dto.path)).find(|p| p.canonicalize().is_ok_and(|p| p == *r)));
        let real = listed.or(real);
        let root = real.as_deref().unwrap_or(root);
        let folder = &root.display().to_string();
        if !self.deps.probe.is_file(&root.join(&exe_name)) {
            return Err(invalid(format!("The game was not found in {}. Pick the folder that holds {}.", root.display(), self.spec.exe_name)));
        }
        let mut map: std::collections::HashMap<String, String> = self.kv_json("game.manual_exes").unwrap_or_default();
        map.insert(folder.clone(), exe_name);
        self.set_kv_json("game.manual_exes", &map)?;
        self.follow_moved_game(root, "manual")?; // before the folder is listed as a new game
        let already = self.vault().games()?.iter().any(|g| &g.root == folder);
        if !already && !hz_locate::find_installs(self.deps.probe.as_ref(), &self.spec).iter().any(|f| f.root == root) {
            self.vault().add_game(folder, "manual", None)?;
        }
        self.rescan()?;
        let id = lock(&self.game).installs.iter().find(|i| std::path::Path::new(&i.dto.path) == root).map(|i| i.dto.id.clone());
        match id {
            Some(id) => self.select_install(&id),
            None => Err(not_found("That folder could not be added. Try again.")),
        }
    }

    pub fn select_install(&self, id: &str) -> Res<GameStatus> {
        {
            let mut gc = lock(&self.game);
            if !gc.installs.iter().any(|i| i.dto.id == id) {
                return Err(not_found("That game install is no longer there. Rescan and try again."));
            }
            gc.active = Some(id.to_owned());
        }
        self.set_kv("game.active", id)?;
        let s = self.game_status();
        self.emit("game", &s);
        Ok(s)
    }

    /// Takes a folder that was added by hand off the list, with its loadouts. The mods in it are taken out first. The game
    /// itself is not touched.
    pub fn remove_install(&self, id: &str) -> Res<GameStatus> {
        self.require_game_stopped()?;
        let i = lock(&self.game).installs.iter().find(|i| i.dto.id == id).cloned().ok_or_else(|| not_found("That game install is no longer there. Rescan and try again."))?;
        if i.dto.store != "manual" {
            return Err(invalid("HorizonMods found this install by itself, so it would come back at the next scan. Only a folder you added can be removed."));
        }
        if i.raw.root.is_dir() {
            Deployer::new(&i.raw.root, &self.dirs.state, Box::new(self.running_probe()), Arc::clone(&self.deps.clock)).reset_to_stock()?;
        }
        self.vault().remove_game(i.vault_id)?;
        let mut map: std::collections::HashMap<String, String> = self.kv_json("game.manual_exes").unwrap_or_default();
        map.remove(&i.dto.path);
        self.set_kv_json("game.manual_exes", &map)?;
        if self.kv("game.active").as_deref() == Some(id) {
            self.set_kv("game.active", "")?;
        }
        self.rescan()
    }

    /// Switched-on mods with code that hooks into the game, while the game's build is not one HorizonMods knows (a game
    /// update, usually): they are the ones likely to crash it.
    pub(crate) fn unhooked_warnings(&self, mods: &[PlanMod]) -> Vec<String> {
        let status = self.game_status();
        if status.atlas_issued_at.is_none() || status.hooks.iter().any(|h| h == "pulse") {
            return Vec::new();
        }
        mods.iter()
            .filter(|m| self.manifest_of(&m.ident, &m.rev).is_some_and(|p| p.entry.iter().any(|e| e.kind == EntryKind::Pulse)))
            .map(|m| format!("{} hooks into the game, and HorizonMods has no hook for your game build yet. It may crash the game or do nothing: switch it off until the build is supported.", m.ident))
            .collect()
    }

    /// True when files deployed by the last apply were changed or removed behind our back.
    fn has_drift(&self, install: Option<&Install>) -> bool {
        let Some(i) = install else { return false };
        let d = Deployer::new(&i.raw.root, &self.dirs.state, Box::new(self.running_probe()), Arc::clone(&self.deps.clock));
        matches!(d.state(), Ok(LedgerState::Applied { .. })) && d.verify(false).is_ok_and(|v| !v.is_empty())
    }

    /// True while mod files are in the game folder. They stay there when the game closes.
    fn has_mods_placed(&self, install: Option<&Install>) -> bool {
        let Some(i) = install else { return false };
        let d = Deployer::new(&i.raw.root, &self.dirs.state, Box::new(self.running_probe()), Arc::clone(&self.deps.clock));
        matches!(d.state(), Ok(LedgerState::Applied { mods, .. }) if !mods.is_empty())
    }

    pub fn game_status(&self) -> GameStatus {
        self.ensure_atlas_loaded();
        let (installs, active, atlas, live) = {
            let gc = lock(&self.game);
            let active = gc.installs.iter().find(|i| Some(&i.dto.id) == gc.active.as_ref()).cloned();
            (gc.installs.iter().map(|i| i.dto.clone()).collect::<Vec<_>>(), active, gc.atlas.clone(), gc.atlas_live)
        };
        let (state, issued, hooks) = match &atlas {
            Some((a, fresh)) => match identified(a, active.as_ref()) {
                Some(b) => {
                    let s = if live { AtlasState::Verified } else if *fresh == Freshness::Fresh { AtlasState::Cached } else { AtlasState::Stale };
                    (s, Some(a.issued_at.clone()), b.hooks.clone())
                }
                None => (AtlasState::UnknownBuild, Some(a.issued_at.clone()), Vec::new()),
            },
            None => (AtlasState::UnknownBuild, None, Vec::new()),
        };
        GameStatus {
            installs,
            active_id: active.as_ref().map(|i| i.dto.id.clone()),
            atlas: state,
            atlas_issued_at: issued,
            running: self.is_game_running(),
            drift: self.has_drift(active.as_ref()),
            mods_placed: self.has_mods_placed(active.as_ref()),
            hooks,
        }
    }

    pub fn is_online(&self) -> bool {
        self.online.load(Ordering::Relaxed)
    }
}
