//! Preview, Launch (modded / stock / safe), Reset to stock and the launch state machine.
use super::bisect::{Bisect, Outcome};
use super::dto::{ApplyPreview, Compat, DeployMethod, LaunchMode, LaunchPhase, LaunchState, Overwrite, TransferState};
use super::game::Install;
use super::{Backend, GameProcess, Res, lock};
use crate::error::{invalid, user_message};
use hz_apply::{Deployer, Launch, LedgerState, Plan, PlanMod, StagedPack};
use hz_kernel::{AppError, CancelToken, EventSink, Progress};
use hz_locate::LaunchPlan;
use std::sync::Arc;
use std::sync::atomic::Ordering;

/// The started process, the Safe round, and whether a launcher or loader started it (it may end while the game goes on).
type Started = (Box<dyn GameProcess>, Option<(u32, usize)>, bool);

/// How long a launcher that has exited is given to show the game it started, and how often the game is looked for.
const HANDOFF_WAIT: std::time::Duration = if cfg!(test) { std::time::Duration::from_millis(400) } else { std::time::Duration::from_secs(25) };
const HANDOFF_POLL: std::time::Duration = if cfg!(test) { std::time::Duration::from_millis(10) } else { std::time::Duration::from_secs(2) };
/// How long the game has to be gone while its launcher is still open before the launch is over: a game can start itself again, and
/// a launcher made for one game closes with it and then tells how it went.
const GAME_GONE: std::time::Duration = if cfg!(test) { std::time::Duration::from_millis(200) } else { std::time::Duration::from_secs(10) };
/// A game started directly that ended within this may be one its store starts again: Steam and others do that with a game that was
/// not started through them.
const GAME_QUICK: std::time::Duration = std::time::Duration::from_secs(10);
/// A launcher that ran for less than this without the game showing up most likely never started it. A port that runs the game
/// inside itself looks the same, but stays open while the player plays.
const LAUNCHER_QUICK: std::time::Duration = if cfg!(test) { std::time::Duration::from_millis(200) } else { std::time::Duration::from_secs(30) };

fn is_exe(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".exe")
}

/// The program of a mod loader, ready to be started.
fn loader_exe(root: &std::path::Path, id: &str, l: &Launch) -> Res<std::path::PathBuf> {
    let exe = l.exe.join_to(root);
    if !exe.is_file() {
        return Err(invalid(format!("The mod loader {id} is missing its file {}. Reinstall it from the Garage.", l.exe.as_str())));
    }
    if !is_exe(l.exe.as_str()) {
        super::port_install::make_runnable(&exe)?; // a pack does not say which files are programs
    }
    Ok(exe)
}

/// Why a program did not start. Our own words (from the spawner) are kept; the system's are put in English.
pub(super) fn spawn_error(e: &std::io::Error) -> String {
    if e.raw_os_error().is_none() && e.get_ref().is_some() { e.to_string() } else { hz_kernel::io_message(e) }
}

pub struct LaunchCtl {
    state: LaunchState,
    bisect: Option<Bisect>,
}

impl Default for LaunchCtl {
    fn default() -> Self {
        Self { state: LaunchState::idle(""), bisect: None }
    }
}

impl LaunchCtl {
    fn busy(&self) -> bool {
        matches!(self.state.phase, LaunchPhase::Applying | LaunchPhase::Verifying | LaunchPhase::Starting | LaunchPhase::Running)
    }
}

/// Shows apply progress in the launch banner.
struct ApplySink<'a>(&'a Backend, LaunchMode);

impl EventSink for ApplySink<'_> {
    fn progress(&self, _task: &str, p: Progress) {
        let message = format!("Applying mods ({}%)", (p.fraction() * 100.0) as u32);
        self.0.set_launch(LaunchState { phase: LaunchPhase::Applying, mode: Some(self.1), message, suspect: None });
    }

    fn log(&self, message: &str) {
        self.0.notice("apply", message);
    }
}

impl Backend {
    pub fn launch_state(&self) -> LaunchState {
        lock(&self.launch).state.clone()
    }

    /// A launch is being prepared or the game is running.
    pub(crate) fn launch_busy(&self) -> bool {
        lock(&self.launch).busy()
    }

    /// Updating the app restarts it, which would lose track of a running game and cut off whatever is being written.
    pub fn ready_to_restart(&self) -> Res<()> {
        if self.launch_busy() || self.is_game_running() {
            return Err(invalid("Close the game first, then update HorizonMods."));
        }
        drop(self.one_port_at_a_time().map_err(|_| invalid("A port is being installed or removed. Wait until it is done, then update HorizonMods."))?);
        if self.transfers_list().iter().any(|t| matches!(t.state, TransferState::Active | TransferState::Verifying | TransferState::Queued)) {
            return Err(invalid("Mods are still downloading. Wait until they are done or pause them, then update HorizonMods."));
        }
        Ok(())
    }

    fn set_launch(&self, state: LaunchState) {
        if state.phase == LaunchPhase::Failed {
            self.log(&format!("launch failed: {}", state.message));
        }
        lock(&self.launch).state = state.clone();
        self.emit("launch", &state);
    }

    fn deployer(&self, install: &Install) -> Deployer {
        self.deployer_at(&install.raw.root)
    }

    pub(crate) fn deployer_at(&self, root: &std::path::Path) -> Deployer {
        Deployer::new(root, &self.dirs.state, Box::new(self.running_probe()), Arc::clone(&self.deps.clock)).copy_only(self.stored_settings().deploy == DeployMethod::Copy)
    }

    fn ledger_files(&self, install: &Install) -> usize {
        match self.deployer(install).state() {
            Ok(LedgerState::Applied { files, .. }) => files,
            _ => 0,
        }
    }

    pub fn apply_preview(&self, mode: LaunchMode) -> Res<ApplyPreview> {
        let install = self.active_install()?;
        let mut warnings = Vec::new();
        if self.is_game_running() {
            warnings.push("The game is running. Close it before launching.".to_owned());
        }
        let status = self.game_status();
        if status.drift {
            warnings.push("Game files changed since the last apply. Launching will put things back in order.".to_owned());
        }
        let files_to_restore = self.ledger_files(&install);
        if mode == LaunchMode::Stock {
            return Ok(ApplyPreview { mode, files_to_write: 0, files_to_restore, overwrites: vec![], warnings });
        }
        if mode == LaunchMode::Safe {
            if lock(&self.launch).bisect.is_none() {
                warnings.push("The first Safe launch runs without any mods, to see if a mod is the cause at all. The next ones switch your mods on in groups.".to_owned());
            } else {
                warnings.push("This Safe launch puts in only one group of your mods, so fewer files than listed here.".to_owned());
            }
        }
        let plan_mods = self.enabled_plan_mods()?;
        Self::refuse_missing_needs(&plan_mods)?;
        self.refuse_wrong_versions(&plan_mods)?;
        if mode == LaunchMode::Safe && lock(&self.launch).bisect.is_none() {
            return Ok(ApplyPreview { mode, files_to_write: 0, files_to_restore, overwrites: vec![], warnings });
        }
        warnings.extend(self.unreviewed_code_warnings(&plan_mods));
        warnings.extend(self.unhooked_warnings(&plan_mods));
        let plan = hz_apply::plan_in(&install.raw.root, &plan_mods)?;
        // Files the last apply placed are the launcher's own: they are swapped, not backed up as the game's originals.
        let ours = self.deployer(&install).placed_files().unwrap_or_default();
        let existing = plan.files.iter().filter(|f| !ours.contains(&f.dest) && std::fs::symlink_metadata(f.dest.join_to(&install.raw.root)).is_ok()).count();
        if existing > 0 {
            warnings.push(format!("{} already in the game's horizon folder will be backed up and put back when you reset or launch stock.", count(existing, "file")));
        }
        for m in self.library_list()?.iter().filter(|m| m.enabled && matches!(m.compat, Compat::Incompatible | Compat::NeedsUpdate)) {
            warnings.push(format!("{} was made for a different game build and may not work.", m.title));
        }
        for m in self.library_list()?.iter().filter(|m| m.enabled) {
            if let Some(note) = &m.host_note {
                warnings.push(format!("{} is {note}, so it may not work well.", m.title));
            }
        }
        let entries = self.active_entries()?.1;
        warnings.extend(self.clashes(&entries).into_iter().filter(|c| c.kind == "declared").map(|c| c.explanation));
        let overwrites = plan
            .conflicts
            .iter()
            .flat_map(|c| c.losers.iter().map(|l| Overwrite { path: c.dest.as_str().to_owned(), from: l.clone(), to: c.winner.clone() }))
            .collect();
        Ok(ApplyPreview { mode, files_to_write: plan.files.len(), files_to_restore, overwrites, warnings })
    }

    /// Emergency reset: uses only the Ledger, so it works without sign-in and with a broken database.
    /// Returns what could not be put back, in plain sentences; empty when the game is stock.
    pub fn reset_to_stock(&self) -> Res<Vec<String>> {
        if self.is_game_running() {
            return Err(invalid("Close the game first, then reset to stock."));
        }
        let (undone, missing) = self.undo_everywhere().map_err(|e| match e {
            hz_apply::ApplyError::GameRunning => invalid("Close the game first, then reset to stock."),
            other => AppError::from(other),
        })?;
        let restored = undone.files;
        self.tell_undone(&undone);
        let mut left: Vec<String> = super::placed::lost_text(&undone.lost).into_iter().collect();
        for root in &missing {
            let text = format!("Mod files are still in {}, which is not there now (an unplugged drive, or a moved game). Reset to stock again when it is back, or add the game's new folder in Settings.", root.display());
            self.notice("files", &text);
            left.push(text);
        }
        self.launches.fetch_add(1, Ordering::SeqCst); // whoever still waits for the last game to come back stops here
        self.remove_loader_logs(0); // before the next line, which forgets where the port is
        self.runner_proxy_remove();
        lock(&self.launch).bisect = None;
        self.set_launch(LaunchState::idle(format!("Back to stock ({} restored).", count(restored, "file"))));
        let status = self.game_status();
        self.emit("game", &status);
        Ok(left)
    }

    /// Applies (or reverts) the mods and starts the game. Returns once the game process is running.
    pub fn launch(self: &Arc<Self>, mode: LaunchMode) -> Res<()> {
        {
            // looked at and taken under one lock, so two clicks cannot both start a launch
            let mut lc = lock(&self.launch);
            if lc.busy() {
                return Err(invalid("A launch is already in progress."));
            }
            lc.state = LaunchState { phase: LaunchPhase::Applying, mode: Some(mode), message: "Getting ready".into(), suspect: None };
        }
        let nr = self.launches.fetch_add(1, Ordering::SeqCst) + 1;
        self.emit("launch", &self.launch_state());
        let result = self.prepare_and_spawn(mode);
        match result {
            Ok((proc, round, handoff)) => {
                let msg = match round {
                    Some((r, 0)) => format!("Safe launch, round {r}: starting without mods, to see if a mod is the cause at all."),
                    Some((r, n)) => format!("Safe launch, round {r}: testing {}.", count(n, "mod")),
                    None => "Game is running.".to_owned(),
                };
                self.set_launch(LaunchState { phase: LaunchPhase::Running, mode: Some(mode), message: msg, suspect: None });
                let me = Arc::clone(self);
                std::thread::spawn(move || me.watch_game(nr, proc, mode, handoff));
                Ok(())
            }
            Err(e) => {
                self.set_launch(LaunchState { phase: LaunchPhase::Failed, mode: Some(mode), message: user_message(&e), suspect: None });
                Err(e)
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn console_build_for_test(exe: &std::path::Path) -> bool {
        is_console_build(exe)
    }

    fn prepare_and_spawn(&self, mode: LaunchMode) -> Res<Started> {
        let install = self.active_install()?;
        self.require_game_stopped()?;
        self.remove_loader_logs(1 << 20);
        let step = |phase, message: &str| self.set_launch(LaunchState { phase, mode: Some(mode), message: message.to_owned(), suspect: None });
        self.pengvin_core_renew()?;
        let custom = self.chosen_launcher()?;
        let core = custom.as_ref().map(|_| super::core_api::find(&self.launcher_get())).transpose()?.flatten();
        if let Some(core) = &core {
            step(LaunchPhase::Applying, &format!("Asking {} whether it can run the game", core.name));
            let ready = self.core_check(core, &self.core_request(&install.raw, &[])?)?;
            if let Some(saves) = &ready.saves {
                self.saves_adopt_from_core(saves);
            }
        }
        if mode != LaunchMode::Stock {
            step(LaunchPhase::Applying, "Copying your saves");
            self.snapshot_before_launch();
        }
        step(LaunchPhase::Applying, if mode == LaunchMode::Stock { "Restoring original files" } else { "Applying mods" });
        let mut hosted = Vec::new();
        let deployer = self.deployer(&install);
        let mut round = None;
        let mut loader: Option<(String, Launch)> = None;
        let mut plugins = false;
        match mode {
            LaunchMode::Stock => {
                self.tell_undone(&deployer.reset_to_stock()?);
                self.runner_proxy_remove();
            }
            LaunchMode::Modded | LaunchMode::Safe => {
                // Revocations reach this launch, not one six hours later: an emergency revocation must not wait.
                self.index_refresh_before_launch();
                self.hold_adult_mods();
                self.take_out_revoked(); // also when this launch then stops, for example with no mods left
                let mut mods = self.enabled_plan_mods()?;
                if mods.is_empty() {
                    let revoked: Vec<String> = self.library_list()?.into_iter().filter(|m| m.revoked.is_some()).map(|m| m.ident).collect();
                    if !revoked.is_empty() {
                        return Err(invalid(format!("No mods are switched on. HorizonMods moderators revoked {}, so it stays off. Turn on other mods in the Garage, or launch stock.", revoked.join(", "))));
                    }
                    return Err(invalid("No mods are switched on. Turn some on in the Garage, or launch stock."));
                }
                Self::refuse_missing_needs(&mods)?;
                self.refuse_wrong_versions(&mods)?;
                self.verify_before_launch(&mods)?;
                loader = Self::the_loader(&mods)?;
                // before a file is touched: a game that cannot be started is not worth changing its folder for
                if custom.is_none() && loader.is_none() {
                    if is_console_build(&install.raw.exe) {
                        return Err(invalid(CONSOLE_BUILD));
                    }
                    self.deps.spawner.can_start(&install.raw.exe).map_err(invalid)?;
                }
                // a loader that is a Windows program can itself be started through wine or the like
                let through = |l: &Launch| cfg!(not(windows)) && core.is_none() && is_exe(l.exe.as_str()) && custom.as_ref().is_some_and(|(exe, _, standalone)| !standalone && !is_exe(&exe.to_string_lossy()));
                if let (Some(_), Some((id, _))) = (&custom, loader.as_ref().filter(|(_, l)| !through(l))) {
                    return Err(invalid(format!("A launcher is set in Settings and the mod loader {id} is switched on. Use one: remove the launcher in Settings or switch the loader off.")));
                }
                if mode == LaunchMode::Safe {
                    // the loader starts the game, so it is never one of the suspects
                    let loader_id = loader.as_ref().map(|(id, _)| id.as_str());
                    let suspects: Vec<PlanMod> = mods.iter().filter(|m| Some(m.ident.as_str()) != loader_id).cloned().collect();
                    if suspects.is_empty() {
                        return Err(invalid("Safe launch needs at least one mod besides the mod loader."));
                    }
                    let (keep, r) = self.next_safe_trial(&suspects)?;
                    mods.retain(|m| keep.contains(&m.ident) || Some(m.ident.as_str()) == loader_id);
                    round = Some(r);
                } else {
                    lock(&self.launch).bisect = None;
                }
                // the plugin loader goes in after the Safe trial has picked its mods, so it never counts as a suspect
                let loader_files = self.loader_for(&install.raw.root, core.as_ref(), &mods)?;
                if let Some(core) = core.as_ref().filter(|c| c.plugins) {
                    hosted = self.core_plugins(core, &install.raw.root, &mods)?;
                }
                plugins = loader_files.is_some();
                if let Some(own) = self.with_options(loader_files, &mods)? {
                    mods.push(own);
                }
                let plan = hz_apply::plan_in(&install.raw.root, &mods)?;
                self.apply_plan(&deployer, &plan, mode)?;
            }
        }
        let handoff = custom.is_some() || loader.is_some();
        let plan = match (&custom, &loader) {
            (Some((exe, args, false)), Some((id, l))) => {
                let mut args = args.clone();
                args.push(loader_exe(&install.raw.root, id, l)?.display().to_string());
                args.extend(l.args.iter().cloned());
                LaunchPlan::via_wrapper(&install.raw, exe.clone(), args)
            }
            (Some((exe, args, true)), _) => LaunchPlan::standalone(exe.clone(), args.clone()),
            (Some((exe, args, false)), _) => LaunchPlan::via_wrapper(&install.raw, exe.clone(), args.clone()),
            (None, None) if is_console_build(&install.raw.exe) => {
                return Err(invalid(CONSOLE_BUILD));
            }
            (None, None) => LaunchPlan::direct(&install.raw),
            (None, Some((id, l))) => {
                LaunchPlan::via_wrapper(&install.raw, loader_exe(&install.raw.root, id, l)?, l.args.clone())
            }
        };
        // Wine-based ports keep their own xinput1_4.dll unless told to prefer the one beside the game
        let plan = if plugins {
            let ours = "xinput1_4=n,b";
            plan.with_env("WINEDLLOVERRIDES", &std::env::var("WINEDLLOVERRIDES").map_or_else(|_| ours.to_owned(), |old| format!("{old};{ours}")))
        } else {
            plan
        };
        let plan = if core.is_some() { super::core_api::with_request(plan, &self.core_request(&install.raw, &hosted)?) } else { plan };
        step(LaunchPhase::Starting, &loader.as_ref().map_or_else(|| "Starting the game".to_owned(), |(id, _)| format!("Starting the game through {id}")));
        let proc = self.deps.spawner.spawn(&plan).map_err(|e| AppError::new(hz_kernel::ErrorCode::Io, format!("Could not start the game: {}", spawn_error(&e))))?;
        Ok((proc, round, handoff))
    }

    fn apply_plan(&self, deployer: &Deployer, plan: &Plan, mode: LaunchMode) -> Res<()> {
        let report = deployer.apply(plan, &ApplySink(self, mode), &CancelToken::new())?;
        self.tell_undone(&hz_apply::Undone { files: 0, kept: report.kept, lost: report.lost });
        self.set_launch(LaunchState { phase: LaunchPhase::Verifying, mode: Some(mode), message: "Checking the files".into(), suspect: None });
        if !deployer.verify(false)?.is_empty() {
            return Err(invalid("Some files changed while they were being applied. Try again; if it keeps happening, check for another program touching the game folder."));
        }
        Ok(())
    }

    /// The one switched-on pack that declares how to start the game (a mod loader), if any.
    fn the_loader(mods: &[PlanMod]) -> Res<Option<(String, Launch)>> {
        let mut found: Vec<(String, Launch)> = mods
            .iter()
            .filter_map(|m| StagedPack::open(&m.staged).ok().and_then(|s| s.manifest.launch.map(|l| (m.ident.clone(), l))))
            .collect();
        if found.len() > 1 {
            let names: Vec<&str> = found.iter().map(|(id, _)| id.as_str()).collect();
            return Err(invalid(format!("{} are all mod loaders and only one can start the game. Switch all but one off in the Garage.", names.join(", "))));
        }
        Ok(found.pop())
    }

    /// Idents to keep for this Safe trial, and (round, count).
    fn next_safe_trial(&self, enabled: &[PlanMod]) -> Res<(Vec<String>, (u32, usize))> {
        let order = hz_apply::plan(enabled)?.order;
        let mut lc = lock(&self.launch);
        if !lc.bisect.as_ref().is_some_and(|b| b.is_for(&order)) {
            lc.bisect = Some(Bisect::new(order, enabled.iter().map(|m| (m.ident.clone(), m.needs.clone())).collect()));
        }
        let b = lc.bisect.as_mut().ok_or_else(|| invalid("Safe launch could not start."))?;
        let keep = b.start_trial();
        let n = keep.len();
        Ok((keep, (b.round(), n)))
    }

    /// Waits for the game to exit, then settles the launch state (and, for Safe launch, the verdict), unless the game was reset
    /// meanwhile: that launch is over, and the next one has a watcher of its own.
    fn watch_game(&self, nr: u64, mut proc: Box<dyn GameProcess>, mode: LaunchMode, handoff: bool) {
        let began = std::time::Instant::now();
        let before = self.launch_state();
        let core = super::core_api::of(&self.launcher_get()).filter(|_| handoff);
        let (ended, played) = if handoff { self.wait_for_launcher(nr, proc, core.as_ref().map(|c| c.name.as_str())) } else { (Some(proc.wait_success()), false) };
        // a launcher that is still open (Steam in the tray) says nothing about how the game went
        let mut ok = ended.unwrap_or(true);
        let quick = began.elapsed() < LAUNCHER_QUICK;
        // the same goes for a game that its store has started again: what ended first was only the request for it
        let again = !handoff && began.elapsed() < GAME_QUICK && self.follow_handoff(nr, None, before.clone(), "The game has closed. Waiting a moment, in case its store starts it again.");
        ok |= again;
        if self.launch_replaced(nr) {
            return;
        }
        // a core that said why it cannot start the game: there is none to wait for, and no mod is the cause
        let mut report = core.as_ref().map(|_| self.core_report()).unwrap_or_default();
        if let Some(why) = core.as_ref().and_then(|c| self.core_tell(c, &report, &Default::default())) {
            return self.launch_came_to_nothing(mode, why);
        }
        // an engine started directly ends when its game does, so once it reported the start its end is the game's own; unless the
        // game is still there, because the engine only started it
        let own_end = report.started.is_some() && core.as_ref().is_some_and(|c| c.start.is_none()) && !self.is_game_running();
        let handoff = handoff && !own_end;
        // a launcher that stayed open for the whole game (a CNF port's script does) hands nothing off: there is no game to wait for
        let over = ended.is_none() || played && !quick && !self.is_game_running();
        // read again after the wait: a core's own launcher can close long before the engine loads the plugins
        let crashed_loading = || self.core_report().loading.filter(|_| core.is_some() && !self.is_game_running());
        let mut culprit = crashed_loading();
        let followed = culprit.is_some() || !handoff || over || self.follow_handoff(nr, core.as_ref().map(|c| c.name.as_str()), before, "The launcher has closed. Waiting for the game to show up.");
        if self.launch_replaced(nr) {
            return;
        }
        // for the same reason what the engine reported since is told now
        if let Some(c) = &core {
            let told = std::mem::replace(&mut report, self.core_report());
            if let Some(why) = self.core_tell(c, &report, &told) {
                return self.launch_came_to_nothing(mode, why);
            }
        }
        culprit = culprit.or_else(crashed_loading);
        if let Some(id) = culprit {
            return self.plugin_ended_the_game(mode, &id);
        }
        let gave_up = core.as_ref().and_then(|c| self.core_gave_up(c, &report));
        // in Safe launch an error exit still counts: a port that runs the game itself ends like that when the game crashes
        if !followed && quick && if mode == LaunchMode::Safe { ok } else { !played && gave_up.is_none() } {
            // only in Safe launch: a launcher that closed cleanly does not tell whether the game it started crashed
            if played {
                return self.launch_came_to_nothing(mode, "The game ran for only a moment, and the launcher does not tell whether it crashed, so this round of Safe launch does not count. If you closed the game yourself, launch Safe again and play for at least half a minute. If it closed by itself each time, switch mods off in the Garage to find the cause.".to_owned());
            }
            return self.launcher_did_nothing(mode);
        }
        let state = if mode == LaunchMode::Safe {
            self.safe_verdict(!ok)
        } else if let Some(message) = gave_up {
            LaunchState { phase: LaunchPhase::Failed, mode: Some(mode), message, suspect: None }
        } else if !ok && !handoff {
            // A launcher that handed off says nothing about the game, so only the game's own exit counts.
            let message = if mode == LaunchMode::Modded {
                "The game stopped with an error, so it may have crashed. If it happens again, try Safe launch: it switches mods off in groups to find the one that causes it."
            } else {
                "The game stopped with an error. It ran without mods, so a mod is not the cause."
            };
            self.notice("launch", message);
            LaunchState { phase: LaunchPhase::Failed, mode: Some(mode), message: message.to_owned(), suspect: None }
        } else {
            let mods = core.as_ref().map(|c| report.summary(&c.name)).unwrap_or_default();
            LaunchState::idle(format!("The game was closed. {mods}").trim_end())
        };
        self.set_launch(state);
        self.send_session_playtime();
        let status = self.game_status();
        self.emit("game", &status);
    }

    /// Whether the game was reset, or started anew, since the launch with this number.
    fn launch_replaced(&self, nr: u64) -> bool {
        self.launches.load(Ordering::SeqCst) != nr
    }

    /// After a session: send the play time of the mods it ran with, so the last minutes count without waiting.
    fn send_session_playtime(&self) {
        let Ok(i) = self.active_install() else { return };
        if let Ok(hz_apply::LedgerState::Applied { mods, .. }) = self.deployer(&i).state() {
            self.send_playtime_for(&mods);
        }
    }

    /// Waits for the launcher to exit, or for the game to be over when the launcher stays open after it, as a store's does. Tells
    /// whether the launcher ended cleanly (None: it is still open), and whether the game was seen running meanwhile. What a core
    /// reports is shown as it comes: what it is doing until the game starts (preparing shaders can take many minutes), then how
    /// the mods loaded.
    fn wait_for_launcher(&self, nr: u64, mut proc: Box<dyn GameProcess>, core: Option<&str>) -> (Option<bool>, bool) {
        let (tell, ended) = std::sync::mpsc::channel();
        std::thread::spawn(move || tell.send(proc.wait_success()));
        let before = self.launch_state();
        let (mut seen, mut shown) = (None, before.message.clone());
        loop {
            if self.is_game_running() {
                seen = Some(std::time::Instant::now());
            } else if seen.is_some_and(|s| s.elapsed() > GAME_GONE) {
                return (None, true);
            }
            if self.launch_replaced(nr) {
                return (None, false);
            }
            if let Some(core) = core {
                let now = self.core_report().now(core, &before.message);
                if now != shown {
                    self.set_launch(LaunchState { message: now.clone(), ..before.clone() });
                    shown = now;
                }
            }
            match ended.recv_timeout(HANDOFF_POLL) {
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                end => return (Some(end.unwrap_or(false)), seen.is_some()),
            }
        }
    }

    /// A launcher or loader often starts the game and exits at once. The launch is over when the game is, not the launcher:
    /// wait a while for the game to show up, then for it to end. Without it the app would say "closed" while the game plays
    /// and count no play time. Tells whether the game showed up. `before` is what was shown when the launcher was started,
    /// `waiting` what is shown until the game is there. What a core reports is still shown as it comes; once it says that the game
    /// cannot run, nothing is waited for.
    fn follow_handoff(&self, nr: u64, core: Option<&str>, before: LaunchState, waiting: &str) -> bool {
        let mut shown = self.launch_state().message;
        let mut show = |message: &str| {
            let report = core.map(|_| self.core_report()).unwrap_or_default();
            let now = core.map_or_else(|| message.to_owned(), |c| report.now(c, message));
            if now != shown {
                self.set_launch(LaunchState { message: now.clone(), ..before.clone() });
                shown = now;
            }
            report.error.is_some() && report.started.is_none()
        };
        let started = std::time::Instant::now();
        while !self.is_game_running() {
            if self.launch_replaced(nr) || show(waiting) || started.elapsed() > HANDOFF_WAIT {
                return false;
            }
            std::thread::sleep(HANDOFF_POLL);
        }
        while self.is_game_running() {
            if self.launch_replaced(nr) {
                return false; // that is the game of the next launch
            }
            show(&before.message);
            std::thread::sleep(HANDOFF_POLL);
        }
        true
    }

    /// The launcher (or mod loader) came and went and no game followed: say that, not that the game was closed.
    fn launcher_did_nothing(&self, mode: LaunchMode) {
        let own = std::path::PathBuf::from(self.launcher_get().exe);
        let message = match own.file_name() {
            Some(n) => format!("Your launcher ({}) closed and the game did not show up. If the game never started, check the launcher and its arguments in Settings.", n.to_string_lossy()),
            None => "The mod loader closed and the game did not show up. If the game never started, check the mod loader in the Garage for an update, or switch it off.".to_owned(),
        };
        self.launch_came_to_nothing(mode, message);
    }

    /// The game ended while a plugin was being loaded. That names the mod, so a Safe launch has nothing left to look for.
    fn plugin_ended_the_game(&self, mode: LaunchMode, id: &str) {
        lock(&self.launch).bisect = None;
        self.launch_came_to_nothing(mode, format!("The game stopped while the plugin of {id} was loading, so {id} most likely made it crash. Switch it off in the Garage, or check whether an update is available."));
    }

    /// The game never ran: in Safe launch, this trial says nothing about its mods.
    fn launch_came_to_nothing(&self, mode: LaunchMode, message: String) {
        if let Some(b) = lock(&self.launch).bisect.as_mut().filter(|_| mode == LaunchMode::Safe) {
            b.undo_trial();
        }
        self.notice("launch", &message);
        self.set_launch(LaunchState { phase: LaunchPhase::Failed, mode: Some(mode), message, suspect: None });
        let status = self.game_status();
        self.emit("game", &status);
    }

    fn safe_verdict(&self, crashed: bool) -> LaunchState {
        let titles: std::collections::HashMap<String, String> = self.library_list().unwrap_or_default().into_iter().map(|m| (m.ident, m.title)).collect();
        let name = |id: &str| titles.get(id).cloned().unwrap_or_else(|| id.to_owned());
        let mut lc = lock(&self.launch);
        let Some(b) = lc.bisect.as_mut() else { return LaunchState::idle("The game was closed.") };
        let how = if crashed { "crashed" } else { "ran and closed normally" };
        let trial = b.trial_len();
        let outcome = b.report(crashed);
        let done = !matches!(outcome, Outcome::ModsNext { .. } | Outcome::Narrowed { .. } | Outcome::ConfirmNext(_));
        let (message, suspect) = match outcome {
            Outcome::Narrowed { suspects } => (format!("The game {how} with {} in the test group. {} left: launch Safe again to test the next group.", count(trial, "mod"), count(suspects, "suspect")), None),
            Outcome::ModsNext { suspects } => (format!("The game ran and closed normally without mods, so a mod may be the cause. Launch Safe again to test the first group of {}.", count(suspects, "mod")), None),
            Outcome::ConfirmNext(id) => (format!("The game {how} when {} joined the test group. Launch Safe again to try it without the other mods, to be sure it is the cause.", name(&id)), None),
            Outcome::NotAMod => ("The game crashes without any mods too, so a mod is not the cause. Check the game's own files, or the launcher if you set one in Settings.".to_owned(), None),
            Outcome::OnlyTogether(id) => (format!("{0} runs fine by itself but makes the game crash together with another mod that is on. Turning {0} off should stop the crash, but the other mod may be the one at fault.", name(&id)), Some(id)),
            Outcome::Found(id) => (format!("Found it: {} makes the game crash. Turn it off, or check whether an update is available.", name(&id)), Some(id)),
            Outcome::Inconclusive => ("The game ran fine with every group, so no single mod explains the problem. It may need a specific combination.".to_owned(), None),
        };
        if done {
            lc.bisect = None;
        }
        LaunchState { phase: LaunchPhase::Bisecting, mode: Some(LaunchMode::Safe), message, suspect }
    }
}

const CONSOLE_BUILD: &str = "This folder holds the Xbox Series build of the game, which cannot start by itself (that is why missing-file errors appear). Install a game port in Settings > Game ports, or set a Launcher in Settings.";

/// "1 mod", "2 mods".
fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// The Xbox Series build is named like `game_scarlett_master.exe`; it needs a compatibility port to run on a PC.
pub(crate) fn is_console_build(exe: &std::path::Path) -> bool {
    exe.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.to_lowercase().contains("scarlett"))
}
