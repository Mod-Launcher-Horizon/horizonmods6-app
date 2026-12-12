//! Game detection, build identification against the Atlas, and the running-game probe.
use super::dto::{AtlasState, GameInstall, GameStatus};
use super::{Backend, Res, lock};
use crate::error::{invalid, not_found};
use hz_apply::{Deployer, LedgerState, RunningProbe};
use hz_atlas::{Atlas, AtlasBuild, Freshness};
use hz_locate::ExeIdentity;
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
}

impl RunningProbe for RunningGame {
    fn is_running(&self) -> bool {
        hz_locate::is_game_running(self.procs.as_ref(), &self.exe)
    }
}

fn identified<'a>(a: &'a Atlas, active: Option<&Install>) -> Option<&'a AtlasBuild> {
    let id = active?.identity.as_ref()?;
    hz_atlas::identify(a, &id.version, &id.sha256)
}

fn install_id(store: &str, root: &str) -> String {
    let h = Sha256::digest(root.as_bytes());
    format!("{store}-{}", hex::encode(&h[..4]))
}

impl Backend {
    pub(crate) fn running_probe(&self) -> RunningGame {
        RunningGame { procs: Arc::clone(&self.deps.procs), exe: self.spec.exe_name.clone() }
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
        let found = hz_locate::find_installs(self.deps.probe.as_ref(), &self.spec);
        let mut installs = Vec::new();
        for g in found {
            let identity = hz_locate::identify_exe(&g.exe).ok();
            let store = format!("{:?}", g.store).to_lowercase();
            let root = g.root.display().to_string();
            let build = identity.as_ref().map(|i| i.version.clone());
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
            let dto = GameInstall { id: install_id(&store, &root), store, path: root, build };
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
        let s = self.game_status();
        self.emit("game", &s);
        Ok(s)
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

    /// True when files deployed by the last apply were changed or removed behind our back.
    fn has_drift(&self, install: Option<&Install>) -> bool {
        let Some(i) = install else { return false };
        let d = Deployer::new(&i.raw.root, &self.dirs.state, Box::new(self.running_probe()), Arc::clone(&self.deps.clock));
        matches!(d.state(), Ok(LedgerState::Applied { .. })) && d.verify(false).is_ok_and(|v| !v.is_empty())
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
            hooks,
        }
    }

    pub fn is_online(&self) -> bool {
        self.online.load(Ordering::Relaxed)
    }
}
