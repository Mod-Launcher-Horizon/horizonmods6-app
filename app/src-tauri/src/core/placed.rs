//! What HorizonMods has put in the game folders, looked at outside a launch: taking a mod's files out at once (a
//! revocation, an uninstall), finding a game that was moved with its mods in place, and telling the person about files
//! that were left alone because they are no longer the ones placed. Everything goes through the Ledger of each game folder.
use super::{Backend, Res};
use hz_apply::{ApplyError, Deployer, Kept, LedgerState, PlanMod, RealFs, Recovery, Undone};
use hz_kernel::{CancelToken, EventSink, Progress};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The set of revoked mods whose files could not be taken out yet, so the person is told once, not every 30 seconds.
const TOLD: &str = "placed.revoked_told";

struct Quiet;

impl EventSink for Quiet {
    fn progress(&self, _: &str, _: Progress) {}
    fn log(&self, _: &str) {}
}

fn listed(names: &[String]) -> String {
    match names.len() {
        0..=3 => names.join(", "),
        n => format!("{} and {} more", names[..3].join(", "), n - 3),
    }
}

/// What to say about files that were not deleted, if any.
fn kept_text(kept: &[Kept]) -> Option<String> {
    let left: Vec<String> = kept.iter().filter(|k| k.moved_to.is_none()).map(|k| k.dest.as_str().to_owned()).collect();
    let moved: Vec<String> = kept.iter().filter(|k| !k.again).filter_map(|k| k.moved_to.as_ref()).map(|p| p.display().to_string()).collect();
    let mut out = Vec::new();
    if !left.is_empty() {
        out.push(format!("{} in the game folder is no longer the file HorizonMods put there (another program probably replaced it), so it was left alone.", listed(&left)));
    }
    if !moved.is_empty() {
        out.push(format!("Files in the mods folder were changed or replaced by something else since the last launch. They were not deleted, only moved: {}.", listed(&moved)));
    }
    let edits: Vec<String> = kept.iter().filter(|k| k.again).filter_map(|k| Some(format!("{} (saved as {})", k.dest.as_str(), k.moved_to.as_ref()?.display()))).collect();
    if !edits.is_empty() {
        out.push(format!("Your changes to mod settings were saved: {}. They go back in when the same version of the mod is placed again.", listed(&edits)));
    }
    (!out.is_empty()).then(|| out.join(" "))
}

/// What to say about originals that are gone, if any.
pub(crate) fn lost_text(lost: &[hz_apply::SafePath]) -> Option<String> {
    let names: Vec<String> = lost.iter().map(|d| d.as_str().to_owned()).collect();
    (!names.is_empty()).then(|| format!("The originals of these game files are gone from the .hz-backup folder in the game folder, so a mod's version is still in place: {}. Let your game store verify the game files to get the originals back.", listed(&names)))
}

impl Backend {
    pub(crate) fn tell_kept(&self, kept: &[Kept]) {
        if let Some(text) = kept_text(kept) {
            self.notice("files", &text);
        }
    }

    pub(crate) fn tell_undone(&self, u: &Undone) {
        self.tell_kept(&u.kept);
        if let Some(text) = lost_text(&u.lost) {
            self.notice("files", &text);
        }
    }

    /// The deployer of every game folder with a Ledger that can be read.
    fn placed_in(&self) -> Vec<(PathBuf, Deployer)> {
        hz_apply::ledgers(&self.dirs.state)
            .into_iter()
            .filter_map(|(_, root)| root)
            .map(|root| {
                let d = self.deployer_at(&root);
                (root, d)
            })
            .collect()
    }

    /// The Ledger is the only thing that can undo a half-finished apply, so this runs before anything else.
    pub(crate) fn recover_ledgers(&self) {
        for (dir, root) in hz_apply::ledgers(&self.dirs.state) {
            // Without a readable game folder in it, only the Ledger itself can be tidied up (or reported as damaged).
            let d = match &root {
                Some(r) => self.deployer_at(r),
                None => Deployer::new(&self.dirs.root, &dir, Box::new(self.running_probe()), Arc::clone(&self.deps.clock)),
            };
            match d.recover() {
                Ok(Recovery::RolledBack) => self.notice("recovery", "The last launch was interrupted. Your game files were returned to stock."),
                Ok(Recovery::ResetCompleted) => self.notice("recovery", "An interrupted reset to stock was finished."),
                // An unplugged drive: the Ledger waits for it.
                Ok(Recovery::Clean | Recovery::StillApplied) | Err(ApplyError::GameMissing(_)) => {}
                Err(e) => self.notice("recovery", &format!("Could not check the last launch: {e}. Use Reset to stock if the game misbehaves.")),
            }
        }
    }

    /// Undoes what was placed in every game folder. Returns what was done and the folders that are not there now.
    pub(crate) fn undo_everywhere(&self) -> Result<(Undone, Vec<PathBuf>), ApplyError> {
        let (mut done, mut missing) = (Undone::default(), Vec::new());
        for (dir, _) in hz_apply::ledgers(&self.dirs.state) {
            match hz_apply::reset_to_stock(&dir, &self.running_probe(), &RealFs, self.deps.clock.as_ref()) {
                Ok(u) => {
                    done.files += u.files;
                    done.kept.extend(u.kept);
                    done.lost.extend(u.lost);
                }
                Err(ApplyError::GameMissing(root)) => missing.push(root),
                Err(e) => return Err(e),
            }
        }
        Ok((done, missing))
    }

    /// Takes the files of the placed mods for which `gone` is true out of the game folders now, not at the next launch.
    /// The folder goes back to stock and the other mods are placed again. Returns the mods taken out.
    pub(crate) fn take_out(&self, gone: &dyn Fn(&str, &str) -> bool) -> Result<Vec<String>, ApplyError> {
        let mut out = Vec::new();
        for (root, d) in self.placed_in() {
            let Ok(LedgerState::Applied { mods, .. }) = d.state() else { continue };
            let these: Vec<String> = mods.iter().filter(|(i, r)| gone(i, r)).map(|(i, _)| i.clone()).collect();
            if these.is_empty() || !root.is_dir() {
                continue;
            }
            self.tell_undone(&d.reset_to_stock()?);
            out.extend(these);
            if self.put_back(&root, &d, &mods, gone).is_err() {
                self.notice("files", "The other mods were taken out of the game folder too. The next launch with mods puts them back.");
            }
        }
        out.sort();
        out.dedup();
        Ok(out)
    }

    /// Places again, of the mods that were in the folder, those that are still switched on and not `gone`. Only for the game
    /// in use: the switched-on mods are its own.
    fn put_back(&self, root: &Path, d: &Deployer, were: &[(String, String)], gone: &dyn Fn(&str, &str) -> bool) -> Res<()> {
        let active = self.active_install().is_ok_and(|i| i.raw.root == root);
        let mut mods: Vec<PlanMod> = if active { self.enabled_plan_mods()? } else { Vec::new() };
        mods.retain(|m| !gone(&m.ident, &m.rev) && were.iter().any(|(i, r)| *i == m.ident && *r == m.rev));
        if mods.is_empty() {
            self.runner_proxy_remove();
            return Ok(());
        }
        self.verify_before_launch(&mods)?;
        let loader = self.loader_for(root, super::core_api::of(&self.launcher_get()).as_ref(), &mods)?;
        if let Some(own) = self.with_options(loader, &mods)? {
            mods.push(own);
        }
        d.apply(&hz_apply::plan_in(root, &mods)?, &Quiet, &CancelToken::new())?;
        Ok(())
    }

    /// A revoked mod must not run even when the game is started without HorizonMods: its files leave the game folder as soon
    /// as the revocation is known, or as soon as the game is closed.
    pub(crate) fn take_out_revoked(&self) {
        let applied: Vec<(String, String)> = self
            .placed_in()
            .iter()
            .filter_map(|(root, d)| root.is_dir().then(|| d.state().ok()).flatten())
            .filter_map(|s| if let LedgerState::Applied { mods, .. } = s { Some(mods) } else { None })
            .flatten()
            .collect();
        if applied.is_empty() {
            return; // nothing is placed: no need to read the index
        }
        let Some(c) = self.index_cached() else { return };
        let gone = |ident: &str, rev: &str| c.index.is_revoked(ident, rev);
        let placed: Vec<String> = applied.into_iter().filter(|(i, r)| gone(i, r)).map(|(i, _)| i).collect();
        if placed.is_empty() {
            if self.kv(TOLD).is_some_and(|t| !t.is_empty()) {
                let _ = self.set_kv(TOLD, "");
            }
            return;
        }
        let why_not = match self.take_out(&gone) {
            Ok(out) => {
                self.notice("files", &format!("HorizonMods took the files of {} out of the game folder, because of the revocation.", listed(&out)));
                let status = self.game_status();
                self.emit("game", &status);
                return;
            }
            Err(ApplyError::Busy) => return,
            Err(ApplyError::GameRunning) => "Close the game: they are taken out then.".to_owned(),
            Err(e) => format!("They could not be taken out ({e}). Close the game and anything that uses its folder, then press Reset to stock."),
        };
        let names = listed(&placed);
        if self.kv(TOLD).as_deref() != Some(names.as_str()) {
            let _ = self.set_kv(TOLD, &names);
            self.notice("revoked", &format!("The game folder still contains files of a revoked mod: {names}. {why_not}"));
        }
    }

    /// An uninstalled mod leaves the game folder with it.
    pub(crate) fn take_out_uninstalled(&self, ident: &str) {
        if let Err(e) = self.take_out(&|i, _| i == ident) {
            self.notice("files", &format!("The files of {ident} are still in the game folder ({e}). The next launch, or Reset to stock, takes them out."));
        }
    }

    /// The game at `root` may be one that was moved with its mods in place: then its record and its loadouts move with it.
    pub(crate) fn follow_moved_game(&self, root: &Path, store: &str) -> Res<()> {
        let Some(old) = hz_apply::adopt_moved(&self.dirs.state, root)? else { return self.follow_gone_game(root, store) };
        let (from, to) = (old.display().to_string(), root.display().to_string());
        let games = self.vault().games()?;
        if let Some(row) = games.iter().find(|g| g.root == from)
            && !games.iter().any(|g| g.root == to)
        {
            self.move_game_row(row, &to, store)?;
        }
        self.notice("files", &format!("The game moved from {from} to {to}. HorizonMods found its mods there and goes on from there."));
        self.recover_ledgers(); // what stopped halfway in the old folder can be finished here
        Ok(())
    }

    fn move_game_row(&self, row: &hz_vault::Game, to: &str, store: &str) -> Res<()> {
        self.vault().move_game(row.id, to, store)?;
        if self.kv("game.active").as_deref() == Some(super::game::install_id(&row.store, &row.root).as_str()) {
            self.set_kv("game.active", &super::game::install_id(store, to))?;
        }
        Ok(())
    }

    /// A game folder that is new here, while the game is gone from one that is listed: it was moved without mods in it (Steam
    /// does that), or installed again elsewhere. The loadouts go on with it: nothing else would ever show them again.
    fn follow_gone_game(&self, root: &Path, store: &str) -> Res<()> {
        let to = root.display().to_string();
        let games = self.vault().games()?;
        if games.iter().any(|g| g.root == to) {
            return Ok(());
        }
        let gone: Vec<_> = games.iter().filter(|g| g.store != "none" && self.game_is_gone(Path::new(&g.root))).collect();
        let used = self.kv("game.active").unwrap_or_default();
        let row = gone.iter().find(|g| super::game::install_id(&g.store, &g.root) == used).or(gone.first().filter(|_| gone.len() == 1));
        if let Some(row) = row {
            self.move_game_row(row, &to, store)?;
            self.notice("game", &format!("The game is no longer in {}, and there is one in {to}. Your loadouts go on there.", row.root));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hz_apply::SafePath;

    #[test]
    fn what_was_kept_is_said_in_plain_words() {
        assert_eq!(kept_text(&[]), None);
        let k = |d: &str, to: Option<&str>| Kept { dest: SafePath::parse(d).unwrap(), moved_to: to.map(PathBuf::from), again: false };
        let left = kept_text(&[k("xinput1_4.dll", None)]).unwrap();
        assert!(left.starts_with("xinput1_4.dll in the game folder") && left.ends_with("left alone."), "{left}");
        let many: Vec<Kept> = (0..5).map(|n| k(&format!("horizon/{n}"), Some(&format!("kept/{n}")))).collect();
        assert!(kept_text(&many).unwrap().contains("kept/2 and 2 more"));
        let edit = kept_text(&[Kept { again: true, ..k("horizon/a.ini", Some("edits/a.ini")) }]).unwrap();
        assert_eq!(edit, "Your changes to mod settings were saved: horizon/a.ini (saved as edits/a.ini). They go back in when the same version of the mod is placed again.");
    }
}
