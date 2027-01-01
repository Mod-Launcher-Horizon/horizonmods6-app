use crate::ledger::{self, Method, ModRef, Record};
use crate::lock::InstallLock;
use crate::stage::sha256_of;
use crate::{ApplyError, Fs, IoContext, Plan, RealFs, Result, SafePath};
use hz_kernel::{CancelToken, Clock, EventSink, Progress};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

const BACKUP_DIR: &str = ".hz-backup";
/// The Ledgers of every game folder but the first, by folder.
const GAMES_DIR: &str = "games";
/// Files found where a mod's file was, but that are not the ones placed there: moved here, never deleted.
const KEPT_DIR: &str = ".hz-kept";
/// Beside the Ledger: settings files of mods as the player changed them. The next apply of the same stored file uses them again.
const EDITS_DIR: &str = "edits";
/// The folder only HorizonMods writes mods to. Everything else in the game folder belongs to the game or to other tools.
const MOD_DIR: &str = "horizon/";

/// Tells the deployer whether the game process is alive; the shell supplies the real one.
pub trait RunningProbe: Send + Sync {
    fn is_running(&self) -> bool;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyReport {
    pub id: String,
    pub placed: usize,
    pub linked: usize,
    pub backed_up: usize,
    /// Changed files the previous deployment's undo did not delete.
    pub kept: Vec<Kept>,
    /// See `Undone::lost`.
    pub lost: Vec<SafePath>,
}

/// A file at a path HorizonMods had written to that is no longer the one it placed (another tool replaced it, say). It is
/// never deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub dest: SafePath,
    /// Where it was moved to; `None` when it was left where it is.
    pub moved_to: Option<PathBuf>,
    /// A changed settings file: it goes back in when the same version of the mod is placed again.
    pub again: bool,
}

/// What an undo did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Undone {
    /// Mod files removed and originals put back.
    pub files: usize,
    pub kept: Vec<Kept>,
    /// Game files whose original is no longer in the backup folder (somebody deleted it). The mod's file was left in place.
    pub lost: Vec<SafePath>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recovery {
    Clean,
    /// A complete apply is in place; nothing to do.
    StillApplied,
    /// An apply was interrupted before commit and has been undone.
    RolledBack,
    /// A reset was interrupted and has been finished.
    ResetCompleted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LedgerState {
    Stock,
    Applied { id: String, mods: Vec<(String, String)>, files: usize },
    Interrupted { id: String },
    ResetInProgress,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriftKind {
    Missing,
    SizeChanged,
    Modified,
    ContentDiffers,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drift {
    pub dest: SafePath,
    pub kind: DriftKind,
}

pub struct Deployer {
    game_root: PathBuf,
    state_dir: PathBuf,
    fs: Box<dyn Fs>,
    probe: Box<dyn RunningProbe>,
    clock: Arc<dyn Clock>,
    copy_only: bool,
}

fn meta_mtime_ms(m: &fs::Metadata) -> i64 {
    m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64)
}

fn state_of(records: &[Record]) -> LedgerState {
    let begin = records.iter().find_map(|r| match r {
        Record::Begin { id, mods, .. } => Some((id.clone(), mods.iter().map(|m| (m.ident.clone(), m.rev.clone())).collect::<Vec<_>>())),
        _ => None,
    });
    let Some((id, mods)) = begin else { return LedgerState::Stock };
    if records.iter().any(|r| matches!(r, Record::ResetBegin { .. })) {
        return LedgerState::ResetInProgress;
    }
    match records.iter().find_map(|r| if let Record::Commit { files, .. } = r { Some(*files) } else { None }) {
        Some(files) => LedgerState::Applied { id, mods, files },
        None => LedgerState::Interrupted { id },
    }
}

/// Settings and scripts: small text files a player or the game itself changes in place.
fn people_edit(dest: &SafePath) -> bool {
    const TEXT: [&str; 13] = ["ini", "cfg", "conf", "config", "json", "xml", "toml", "yaml", "yml", "txt", "lua", "csv", "properties"];
    dest.as_str().rsplit('/').next().and_then(|n| n.rsplit_once('.')).is_some_and(|(_, ext)| TEXT.iter().any(|t| ext.eq_ignore_ascii_case(t)))
}

/// Whether `dest` is in the mods' own folder, however that is spelled on disk.
fn in_mod_dir(dest: &SafePath) -> bool {
    dest.as_str().get(..MOD_DIR.len()).is_some_and(|d| d.eq_ignore_ascii_case(MOD_DIR))
}

/// What `Placed` recorded about a file.
struct PlacedAs<'a> {
    src: &'a Path,
    size: u64,
    mtime_ms: i64,
}

fn same_stat(p: &Path, placed: &PlacedAs<'_>) -> bool {
    fs::metadata(p).is_ok_and(|m| m.len() == placed.size && meta_mtime_ms(&m) == placed.mtime_ms)
}

/// Whether the file at `p` is still the one HorizonMods placed: the same size and time, or the same bytes as the stored copy.
fn still_ours(p: &Path, placed: &PlacedAs<'_>) -> bool {
    same_stat(p, placed) || (placed.src.is_file() && matches!((sha256_of(p), sha256_of(placed.src)), (Ok(a), Ok(b)) if a == b))
}

fn not_plain(dir: &SafePath) -> ApplyError {
    ApplyError::UnsafeContent(format!("{} in the game folder is a link, a junction or a file, not a plain folder, so HorizonMods does not move or remove files through it.", dir.as_str()))
}

/// Refuses a link or junction in any folder between `game_root` and `path` (not `path` itself): a rename or delete through one
/// would act outside the game folder. The same test as `ensure_dir`: `symlink_metadata` does not follow links, and to it a
/// junction is not a directory. A folder that is not there is left to the operation itself to report.
fn plain_parents(game_root: &Path, path: &SafePath) -> Result<()> {
    let mut cur = path.parent();
    while let Some(d) = cur {
        let p = d.join_to(game_root);
        match fs::symlink_metadata(&p) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => return Err(not_plain(&d)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(source) => return Err(ApplyError::Io { what: format!("stat {}", p.display()), source }),
        }
        cur = d.parent();
    }
    Ok(())
}

/// Where the changed copy of a settings file is stored. The time of the mod's stored file is part of the name, so a mod that
/// was installed again (or a file the launcher wrote anew) starts from its own settings. `None` when there is no such file.
/// One place for all game folders, because a Ledger is not always in the same directory, and named after the path in the data
/// folder, which can be moved.
fn edit_slot(state_dir: &Path, src: &Path, dest: &SafePath) -> Option<PathBuf> {
    let time = meta_mtime_ms(&fs::metadata(src).ok()?);
    let slot = |dir: &Path, src: &Path| {
        let key: String = Sha256::digest(format!("{}\0{}\0{time}", src.display(), dest.as_str().to_lowercase())).iter().take(12).map(|b| format!("{b:02x}")).collect();
        dir.join(EDITS_DIR).join(key).join(dest.file_name())
    };
    let at = slot(first_dir(state_dir), src.strip_prefix(data_dir(state_dir)).unwrap_or(src));
    // Older versions kept it beside each Ledger, under the whole path.
    let before = slot(state_dir, src);
    if before != at && before.is_file() && !at.exists() {
        let moved = at.parent().is_some_and(|d| fs::create_dir_all(d).is_ok()) && fs::rename(&before, &at).is_ok();
        return Some(if moved { at } else { before });
    }
    Some(at)
}

/// The directory of the first Ledger, for the directory of any of them (see `dir_for`).
fn first_dir(state_dir: &Path) -> &Path {
    let hashed = state_dir.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.len() == 16 && n.bytes().all(|b| b.is_ascii_hexdigit()));
    state_dir.parent().filter(|p| hashed && p.ends_with(GAMES_DIR)).and_then(Path::parent).unwrap_or(state_dir)
}

/// The data folder: the stored mods and the Ledgers are in it.
fn data_dir(state_dir: &Path) -> &Path {
    let first = first_dir(state_dir);
    first.parent().unwrap_or(first)
}

/// The stored file a Ledger names, also when the data folder was moved since: then it is at the same place in the new one.
fn stored_file(state_dir: &Path, src: &Path) -> PathBuf {
    if src.is_file() {
        return src.to_path_buf();
    }
    let parts: Vec<_> = src.components().collect();
    // the folder of the stored mods, the mod's own and the file are the least there is
    let moved = (1..parts.len().saturating_sub(2)).map(|n| data_dir(state_dir).join(parts[n..].iter().collect::<PathBuf>())).find(|p| p.is_file());
    moved.unwrap_or_else(|| src.to_path_buf())
}

/// Whether the stored file is not newer than the copy that was placed, which got its time from it. A disk with coarse times rounds
/// the one of the copy, maybe down: to 10 ms (exFAT), a second (many network drives) or two (FAT).
fn as_old_as_placed(src: &Path, placed_ms: i64) -> bool {
    let step = [2000, 1000, 10].into_iter().find(|step| placed_ms % step == 0).unwrap_or(1);
    fs::metadata(src).is_ok_and(|m| meta_mtime_ms(&m) < placed_ms + step)
}

/// The slot for a changed file, when it is one the next apply may use: a settings file whose stored original is still the one
/// that was placed.
fn edit_slot_of(state_dir: &Path, dest: &SafePath, placed: &PlacedAs<'_>) -> Option<PathBuf> {
    let src = stored_file(state_dir, placed.src);
    let same = as_old_as_placed(&src, placed.mtime_ms);
    (people_edit(dest) && same).then(|| edit_slot(state_dir, &src, dest)).flatten()
}

/// Stores the changed file at `p` in `slot`, complete or not at all, and then takes it out of the game folder.
fn store_edit(fs_: &dyn Fs, p: &Path, slot: &Path) -> Result<()> {
    let dir = slot.parent().unwrap_or(slot);
    fs::create_dir_all(dir).ctx(|| format!("create {}", dir.display()))?;
    let part = dir.join(".part");
    fs_.copy(p, &part).ctx(|| format!("copy {}", p.display()))?;
    fs_.rename(&part, slot).ctx(|| format!("store {}", slot.display()))?;
    fs_.remove_file(p).ctx(|| format!("remove {}", p.display()))
}

/// Moves a file that is not ours out of the way, into the game folder's own `.hz-kept`.
fn keep_aside(fs_: &dyn Fs, game_root: &Path, id: &str, dest: &SafePath) -> Result<PathBuf> {
    plain_parents(game_root, dest)?;
    let base = SafePath::parse(KEPT_DIR)?.join(&SafePath::parse(id)?);
    let mut to = base.join(dest);
    // an earlier try may have kept a file of the same name
    for n in 1..1000 {
        if fs::symlink_metadata(to.join_to(game_root)).is_err() {
            break;
        }
        to = base.join(&SafePath::parse(&format!("{n}"))?).join(dest);
    }
    let mut dirs = Vec::new();
    let mut cur = to.parent();
    while let Some(d) = cur {
        cur = d.parent();
        dirs.push(d);
    }
    // Every folder on the way is made here or is a plain folder already: `is_dir` would follow a junction out of the game.
    for d in dirs.iter().rev() {
        let p = d.join_to(game_root);
        match fs::symlink_metadata(&p) {
            Ok(m) if m.is_dir() => {}
            Ok(_) => return Err(not_plain(d)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => fs_.create_dir(&p).ctx(|| format!("create {}", p.display()))?,
            Err(source) => return Err(ApplyError::Io { what: format!("stat {}", p.display()), source }),
        }
    }
    let (from, held) = (dest.join_to(game_root), to.join_to(game_root));
    fs_.rename(&from, &held).ctx(|| format!("keep {}", from.display()))?;
    Ok(held)
}

/// Undoes everything the ledger records, newest first, then archives the ledger. Every step is
/// decided from what is on disk, so running it again after a crash is safe. A file that is no longer the one that was
/// placed is not deleted: in the mods' own folder, or where an original has to go back, it is moved aside, and anywhere
/// else it stays.
fn undo(fs_: &dyn Fs, state_dir: &Path, now: i64) -> Result<Undone> {
    let path = ledger::path_in(state_dir);
    let records = ledger::read(&path)?;
    let Some(Record::Begin { id, game_root, .. }) = records.iter().find(|r| matches!(r, Record::Begin { .. })).cloned() else {
        // Nothing durable was ever recorded, so nothing was changed.
        if path.exists() {
            fs_.remove_file(&path).ctx(|| format!("remove {}", path.display()))?;
        }
        return Ok(Undone::default());
    };
    // A folder that is not there (an unplugged drive, a moved game) still holds the mods: keep the record of them.
    if !game_root.is_dir() {
        return Err(ApplyError::GameMissing(game_root));
    }
    let first_try = !matches!(records.last(), Some(Record::ResetBegin { .. }));
    if first_try {
        ledger::append(fs_, &path, &Record::ResetBegin { ts: now }, true)?;
    }
    // Once a backup has been moved back, the file at its dest is the user's original and must survive
    // a repeated undo, even though the `Place` record that preceded it is still in the ledger.
    let held_by_dest: std::collections::HashMap<&SafePath, PathBuf> =
        records.iter().filter_map(|r| if let Record::Backup { dest, backup, .. } = r { Some((dest, backup.join_to(&game_root))) } else { None }).collect();
    let placed_as: std::collections::HashMap<&SafePath, PlacedAs<'_>> = records
        .iter()
        .filter_map(|r| if let Record::Placed { dest, src, size, mtime_ms, .. } = r { Some((dest, PlacedAs { src, size: *size, mtime_ms: *mtime_ms })) } else { None })
        .collect();
    let mut undone = Undone::default();
    for rec in records.iter().rev() {
        match rec {
            Record::Place { dest } => {
                let p = dest.join_to(&game_root);
                let held = held_by_dest.get(dest);
                // `symlink_metadata`, not `exists`: an original that is itself a link may lead nowhere from the backup folder
                // On the first try nothing was moved back yet: an original that is not in the backup folder is gone.
                if first_try && held.is_some_and(|h| fs::symlink_metadata(h).is_err()) {
                    undone.lost.push(dest.clone());
                    continue;
                }
                let original_back = held.is_some_and(|h| fs::symlink_metadata(h).is_err());
                let slot = placed_as.get(dest).and_then(|w| edit_slot_of(state_dir, dest, w));
                // Deleting a settings file, or undoing the change, means going back to the mod's own. A second try finds files
                // missing because the first one took them out.
                if let (true, Some(slot), Some(w)) = (first_try, &slot, placed_as.get(dest))
                    && if p.exists() { still_ours(&p, w) && !same_stat(&p, w) } else { p.parent().is_some_and(Path::is_dir) }
                {
                    let _ = fs_.remove_file(slot);
                }
                if !original_back && fs::symlink_metadata(&p).is_ok_and(|m| m.is_file()) {
                    plain_parents(&game_root, dest)?;
                    // Without a `Placed` record the apply stopped halfway through this very file: it is ours.
                    if placed_as.get(dest).is_none_or(|w| still_ours(&p, w)) {
                        fs_.remove_file(&p).ctx(|| format!("remove {}", p.display()))?;
                        undone.files += 1;
                    } else if let Some(slot) = slot.filter(|_| in_mod_dir(dest)) {
                        store_edit(fs_, &p, &slot)?;
                        undone.kept.push(Kept { dest: dest.clone(), moved_to: Some(slot), again: true });
                    } else if held.is_some() || in_mod_dir(dest) {
                        let moved = keep_aside(fs_, &game_root, &id, dest)?;
                        undone.kept.push(Kept { dest: dest.clone(), moved_to: Some(moved), again: false });
                    } else {
                        undone.kept.push(Kept { dest: dest.clone(), moved_to: None, again: false });
                    }
                }
            }
            Record::Backup { dest, backup, .. } => {
                let (orig, held) = (dest.join_to(&game_root), backup.join_to(&game_root));
                if fs::symlink_metadata(&held).is_ok() {
                    // A junction swapped in on either side would bring back a file from elsewhere, or put the original there.
                    plain_parents(&game_root, backup)?;
                    plain_parents(&game_root, dest)?;
                    // The ledger owns this path: whatever sits there now is not the user's original.
                    if fs::symlink_metadata(&orig).is_ok_and(|m| !m.is_dir()) {
                        fs_.remove_file(&orig).ctx(|| format!("remove {}", orig.display()))?;
                    }
                    fs_.rename(&held, &orig).ctx(|| format!("restore {}", orig.display()))?;
                    undone.files += 1;
                }
            }
            Record::Mkdir { path: dir } => {
                let p = dir.join_to(&game_root);
                // Only a plain empty folder of ours goes; a link or junction in its place, or on the way, is not ours.
                let plain = fs::symlink_metadata(&p).is_ok_and(|m| m.is_dir()) && plain_parents(&game_root, dir).is_ok();
                if plain && fs::read_dir(&p).is_ok_and(|mut it| it.next().is_none()) {
                    fs_.remove_dir(&p).ctx(|| format!("remove {}", p.display()))?;
                }
            }
            Record::Begin { .. } | Record::Placed { .. } | Record::Commit { .. } | Record::ResetBegin { .. } => {}
        }
    }
    let archived = state_dir.join(format!("ledger-{id}.archived.jsonl"));
    fs_.rename(&path, &archived).ctx(|| format!("archive ledger to {}", archived.display()))?;
    prune_archives(fs_, state_dir);
    Ok(undone)
}

/// How many finished ledgers stay, for looking into a problem afterwards. Nothing reads them back.
const ARCHIVES: usize = 20;

/// Removes all but the newest finished ledgers. One that cannot be removed simply stays; the undo is already done.
fn prune_archives(fs_: &dyn Fs, state_dir: &Path) {
    let mut old: Vec<(u64, PathBuf)> = fs::read_dir(state_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let ts = name.strip_prefix("ledger-a")?.strip_suffix(".archived.jsonl")?.parse().ok()?;
            Some((ts, e.path()))
        })
        .collect();
    old.sort_unstable();
    old.truncate(old.len().saturating_sub(ARCHIVES));
    for (_, p) in old {
        let _ = fs_.remove_file(&p);
    }
}

/// Emergency reset: returns the game folder to its pre-apply state using only the Ledger in
/// `state_dir`. No database, manifest or staging directory is consulted.
pub fn reset_to_stock(state_dir: &Path, probe: &dyn RunningProbe, fs_: &dyn Fs, clock: &dyn Clock) -> Result<Undone> {
    if probe.is_running() {
        return Err(ApplyError::GameRunning);
    }
    // a game folder nothing was ever placed in has no directory of its own yet
    fs::create_dir_all(state_dir).ctx(|| format!("create {}", state_dir.display()))?;
    let _lock = InstallLock::acquire(state_dir)?;
    undo(fs_, state_dir, clock.now_unix())
}

fn own_dir(state_dir: &Path, game_root: &Path) -> PathBuf {
    state_dir.join(GAMES_DIR).join(&hex::encode(Sha256::digest(game_root.to_string_lossy().as_bytes()))[..16])
}

/// Each game folder has its own Ledger, so what was placed in one is never lost or undone because of another. The first
/// one is `state_dir` itself (where the only Ledger used to be), the others are in `state_dir/games/<hash of the folder>`.
fn dir_for(state_dir: &Path, game_root: &Path) -> PathBuf {
    let own = own_dir(state_dir, game_root);
    if ledger::path_in(&own).is_file() {
        return own;
    }
    match game_root_of(state_dir) {
        Some(other) if other != game_root => own,
        _ => state_dir.to_path_buf(),
    }
}

/// The game folder the Ledger in this directory is about, if it records one.
fn game_root_of(dir: &Path) -> Option<PathBuf> {
    ledger::read(&ledger::path_in(dir)).ok()?.into_iter().find_map(|r| if let Record::Begin { game_root, .. } = r { Some(game_root) } else { None })
}

/// Every Ledger under `state_dir`: the directory it is in, and the game folder it is about (`None` when it cannot be read).
pub fn ledgers(state_dir: &Path) -> Vec<(PathBuf, Option<PathBuf>)> {
    let games = fs::read_dir(state_dir.join(GAMES_DIR)).into_iter().flatten().flatten().map(|e| e.path());
    std::iter::once(state_dir.to_path_buf()).chain(games).filter(|d| ledger::path_in(d).is_file()).map(|d| (d.clone(), game_root_of(&d))).collect()
}

/// When the game was moved to `game_root` with its mods still in place: takes over the Ledger of the old folder, so they can
/// be undone in the new one, and returns the old folder. Only when that folder is gone, and most of the files the Ledger
/// placed are in the new one exactly as they were placed.
pub fn adopt_moved(state_dir: &Path, game_root: &Path) -> Result<Option<PathBuf>> {
    if ledger::path_in(&dir_for(state_dir, game_root)).is_file() && game_root_of(&dir_for(state_dir, game_root)).as_deref() == Some(game_root) {
        return Ok(None);
    }
    for (dir, root) in ledgers(state_dir) {
        let Some(old) = root.filter(|r| r != game_root && !r.is_dir()) else { continue };
        let _lock = InstallLock::acquire(&dir)?;
        let mut records = ledger::read(&ledger::path_in(&dir))?;
        if !matches!(state_of(&records), LedgerState::Applied { .. }) {
            continue;
        }
        let (mut same, mut all) = (0usize, 0usize);
        for r in &records {
            if let Record::Placed { dest, src, size, mtime_ms, .. } = r {
                all += 1;
                same += usize::from(still_ours(&dest.join_to(game_root), &PlacedAs { src, size: *size, mtime_ms: *mtime_ms }));
            }
        }
        if same == 0 || same * 2 < all {
            continue;
        }
        for r in &mut records {
            if let Record::Begin { game_root: g, .. } = r {
                *g = game_root.to_path_buf();
            }
        }
        // The Ledger of a second game folder is kept under that folder's name. Moved before it is rewritten: if this stops
        // in between, the next try finds it there, still about the old folder, and finishes.
        let to = if dir == state_dir { dir.clone() } else { own_dir(state_dir, game_root) };
        if to != dir {
            fs::create_dir_all(&to).ctx(|| format!("create {}", to.display()))?;
            fs::rename(ledger::path_in(&dir), ledger::path_in(&to)).ctx(|| format!("move the ledger to {}", to.display()))?;
            let _ = fs::rename(dir.join(EDITS_DIR), to.join(EDITS_DIR));
        }
        ledger::rewrite(&ledger::path_in(&to), &records)?;
        return Ok(Some(old));
    }
    Ok(None)
}

impl Deployer {
    /// `state_dir` holds the Ledgers of every game folder; this uses the one of `game_root`.
    pub fn new(game_root: &Path, state_dir: &Path, probe: Box<dyn RunningProbe>, clock: Arc<dyn Clock>) -> Self {
        Self { game_root: game_root.to_path_buf(), state_dir: dir_for(state_dir, game_root), fs: Box::new(RealFs), probe, clock, copy_only: false }
    }

    /// Places copies instead of hard links: more disk space, but nothing in the game folder shares its bytes with the
    /// stored copy, so changing one never changes the other.
    pub fn copy_only(mut self, yes: bool) -> Self {
        self.copy_only = yes;
        self
    }

    pub fn with_fs(mut self, fs: Box<dyn Fs>) -> Self {
        self.fs = fs;
        self
    }

    fn guard(&self) -> Result<InstallLock> {
        if self.probe.is_running() {
            return Err(ApplyError::GameRunning);
        }
        fs::create_dir_all(&self.state_dir).ctx(|| format!("create {}", self.state_dir.display()))?;
        InstallLock::acquire(&self.state_dir)
    }

    pub fn state(&self) -> Result<LedgerState> {
        Ok(state_of(&ledger::read(&ledger::path_in(&self.state_dir))?))
    }

    /// The game files the current apply placed: they are the launcher's, not the game's. Empty when the game is stock.
    pub fn placed_files(&self) -> Result<std::collections::HashSet<SafePath>> {
        let recs = ledger::read(&ledger::path_in(&self.state_dir))?;
        if !matches!(state_of(&recs), LedgerState::Applied { .. }) {
            return Ok(std::collections::HashSet::new());
        }
        let start = recs.iter().rposition(|r| matches!(r, Record::Begin { .. })).unwrap_or(0);
        Ok(recs[start..].iter().filter_map(|r| if let Record::Placed { dest, .. } = r { Some(dest.clone()) } else { None }).collect())
    }

    pub fn reset_to_stock(&self) -> Result<Undone> {
        reset_to_stock(&self.state_dir, self.probe.as_ref(), self.fs.as_ref(), self.clock.as_ref())
    }

    /// Run at startup: finishes or undoes whatever a crash left behind.
    pub fn recover(&self) -> Result<Recovery> {
        let _lock = self.guard()?;
        let state = self.state()?;
        let outcome = match state {
            LedgerState::Applied { .. } => return Ok(Recovery::StillApplied),
            LedgerState::Stock => Recovery::Clean,
            LedgerState::Interrupted { .. } => Recovery::RolledBack,
            LedgerState::ResetInProgress => Recovery::ResetCompleted,
        };
        undo(self.fs.as_ref(), &self.state_dir, self.clock.now_unix())?;
        Ok(outcome)
    }

    /// Replaces whatever is deployed with `plan`. On any error the game folder is returned to
    /// stock; if even that fails the Ledger is kept so `recover` can finish the job.
    pub fn apply(&self, plan: &Plan, sink: &dyn EventSink, cancel: &CancelToken) -> Result<ApplyReport> {
        let _lock = self.guard()?;
        let now = self.clock.now_unix();
        if let Some(same) = self.already_applied(plan)? {
            return Ok(same);
        }
        let before = undo(self.fs.as_ref(), &self.state_dir, now)?;
        match self.apply_locked(plan, sink, cancel, now) {
            Ok(r) => {
                // a change that is back in the game folder is nothing to tell the person about
                let back = |k: &Kept| k.again && plan.files.iter().any(|f| f.dest == k.dest && edit_slot(&self.state_dir, &f.src, &f.dest) == k.moved_to);
                Ok(ApplyReport { kept: before.kept.into_iter().filter(|k| !back(k)).collect(), lost: before.lost, ..r })
            }
            Err(e) => {
                if let Err(re) = undo(self.fs.as_ref(), &self.state_dir, now) {
                    sink.log(&format!("rollback incomplete ({re}); run recover"));
                }
                Err(e)
            }
        }
    }

    /// The report of the apply that is in place, when it is this very plan and every file is still as it was placed. Thousands
    /// of files need not be taken out and put in again at each launch then.
    fn already_applied(&self, plan: &Plan) -> Result<Option<ApplyReport>> {
        let records = ledger::read(&ledger::path_in(&self.state_dir))?;
        let LedgerState::Applied { id, mods, .. } = state_of(&records) else { return Ok(None) };
        let root = records.iter().find_map(|r| if let Record::Begin { game_root, .. } = r { Some(game_root) } else { None });
        if root != Some(&self.game_root) || mods != plan.mods {
            return Ok(None);
        }
        let mut placed = std::collections::HashMap::new();
        let (mut linked, mut backed_up) = (0, 0);
        for r in &records {
            match r {
                Record::Placed { dest, src, method, size, mtime_ms } => {
                    linked += usize::from(*method == Method::Link);
                    placed.insert(dest, PlacedAs { src, size: *size, mtime_ms: *mtime_ms });
                }
                Record::Backup { backup, .. } => {
                    backed_up += 1;
                    if fs::symlink_metadata(backup.join_to(&self.game_root)).is_err() {
                        return Ok(None); // the undo says that an original is gone
                    }
                }
                _ => {}
            }
        }
        if placed.len() != plan.files.len() || (self.copy_only && linked > 0) {
            return Ok(None);
        }
        for f in &plan.files {
            let Some(w) = placed.get(&f.dest).filter(|w| w.src == f.src) else { return Ok(None) };
            let target = f.dest.join_to(&self.game_root);
            // the stored file is the one that was placed, or one with the same bytes (the launcher writes some anew each time)
            let as_placed = as_old_as_placed(&f.src, w.mtime_ms);
            // A mod that was installed again is placed again, so that a change made to its settings from now on counts for it.
            if !as_placed && people_edit(&f.dest) && f.ident.contains('/') {
                return Ok(None);
            }
            let unchanged = as_placed || matches!((sha256_of(&target), sha256_of(&f.src)), (Ok(a), Ok(b)) if a == b);
            if !same_stat(&target, w) || !unchanged || plain_parents(&self.game_root, &f.dest).is_err() {
                return Ok(None);
            }
        }
        Ok(Some(ApplyReport { id, placed: placed.len(), linked, backed_up, kept: Vec::new(), lost: Vec::new() }))
    }

    fn apply_locked(&self, plan: &Plan, sink: &dyn EventSink, cancel: &CancelToken, now: i64) -> Result<ApplyReport> {
        let fs_ = self.fs.as_ref();
        let lpath = ledger::path_in(&self.state_dir);
        let id = format!("a{now}");
        let mods = plan.mods.iter().map(|(ident, rev)| ModRef { ident: ident.clone(), rev: rev.clone() }).collect();
        ledger::append(fs_, &lpath, &Record::Begin { id: id.clone(), ts: now, game_root: self.game_root.clone(), mods }, true)?;

        let mut dirs = BTreeSet::new();
        for f in &plan.files {
            let mut cur = f.dest.parent();
            while let Some(d) = cur {
                cur = d.parent();
                dirs.insert(d);
            }
        }
        let total = (dirs.len() + plan.files.len()) as u64;
        let mut done = 0u64;
        let mut tick = |what: &str| -> Result<()> {
            if cancel.is_cancelled() {
                return Err(ApplyError::Cancelled);
            }
            done += 1;
            sink.progress(what, Progress { done, total });
            Ok(())
        };

        for d in &dirs {
            tick("apply")?;
            self.ensure_dir(&lpath, d)?;
        }

        let (mut linked, mut backed_up) = (0, 0);
        for f in &plan.files {
            tick("apply")?;
            let target = f.dest.join_to(&self.game_root);
            match fs::symlink_metadata(&target) {
                Ok(m) if m.is_dir() => return Err(ApplyError::Invalid(format!("{} is a directory in the game folder", f.dest.as_str()))),
                Ok(m) => {
                    let bdir = SafePath::parse(BACKUP_DIR)?;
                    self.ensure_dir(&lpath, &bdir)?;
                    backed_up += 1;
                    let backup = bdir.join(&SafePath::parse(&format!("{id}-{backed_up}"))?);
                    ledger::append(fs_, &lpath, &Record::Backup { dest: f.dest.clone(), backup: backup.clone(), size: m.len() }, true)?;
                    let held = backup.join_to(&self.game_root);
                    fs_.rename(&target, &held).ctx(|| format!("back up {}", target.display()))?;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(source) => return Err(ApplyError::Io { what: format!("stat {}", target.display()), source }),
            }
            ledger::append(fs_, &lpath, &Record::Place { dest: f.dest.clone() }, true)?;
            // Links are free and instant; copying is the fallback for other volumes and FAT. A file people edit in the game
            // folder is always a copy: through a link the edit would change the stored file, and Reset to stock would not see it.
            let method = if !self.copy_only && !people_edit(&f.dest) && fs_.hard_link(&f.src, &target).is_ok() {
                linked += 1;
                Method::Link
            } else {
                let edited = people_edit(&f.dest).then(|| edit_slot(&self.state_dir, &f.src, &f.dest)).flatten().filter(|s| s.is_file());
                let from = edited.as_deref().unwrap_or(&f.src);
                fs_.copy(from, &target).ctx(|| format!("copy {} -> {}", from.display(), target.display()))?;
                Method::Copy
            };
            let m = fs::metadata(&target).ctx(|| format!("stat {}", target.display()))?;
            ledger::append(fs_, &lpath, &Record::Placed { dest: f.dest.clone(), src: f.src.clone(), method, size: m.len(), mtime_ms: meta_mtime_ms(&m) }, false)?;
        }
        ledger::append(fs_, &lpath, &Record::Commit { ts: now, files: plan.files.len() }, true)?;
        Ok(ApplyReport { id, placed: plan.files.len(), linked, backed_up, kept: Vec::new(), lost: Vec::new() })
    }

    fn ensure_dir(&self, lpath: &Path, dir: &SafePath) -> Result<()> {
        let p = dir.join_to(&self.game_root);
        match fs::symlink_metadata(&p) {
            Ok(m) if m.is_dir() => Ok(()),
            Ok(_) => Err(ApplyError::Invalid(format!("{} exists and is not a directory", dir.as_str()))),
            Err(_) => {
                ledger::append(self.fs.as_ref(), lpath, &Record::Mkdir { path: dir.clone() }, true)?;
                self.fs.create_dir(&p).ctx(|| format!("create {}", p.display()))
            }
        }
    }

    /// Quick drift check of the deployed files (size and mtime; with `deep` also content versus
    /// the staged source). Empty result means nothing changed since apply.
    pub fn verify(&self, deep: bool) -> Result<Vec<Drift>> {
        let records = ledger::read(&ledger::path_in(&self.state_dir))?;
        let LedgerState::Applied { .. } = state_of(&records) else {
            return Err(ApplyError::Invalid("no completed apply to verify".into()));
        };
        let mut drift = Vec::new();
        for r in &records {
            let Record::Placed { dest, src, size, mtime_ms, .. } = r else { continue };
            let p = dest.join_to(&self.game_root);
            let kind = match fs::metadata(&p) {
                Err(_) => Some(DriftKind::Missing),
                Ok(m) if m.len() != *size => Some(DriftKind::SizeChanged),
                Ok(m) if meta_mtime_ms(&m) != *mtime_ms => Some(DriftKind::Modified),
                Ok(_) if deep && src.exists() && sha256_of(&p)? != sha256_of(src)? => Some(DriftKind::ContentDiffers),
                Ok(_) => None,
            };
            if let Some(kind) = kind {
                drift.push(Drift { dest: dest.clone(), kind });
            }
        }
        Ok(drift)
    }
}

#[cfg(test)]
mod prune_tests {
    use super::*;

    #[test]
    fn only_the_newest_finished_ledgers_stay_and_nothing_else_is_touched() {
        let dir = tempfile::tempdir().unwrap();
        // 9 and 100 would sort the wrong way round as text
        for n in 81..=105 {
            fs::write(dir.path().join(format!("ledger-a{n}.archived.jsonl")), "x").unwrap();
        }
        for other in ["ledger.jsonl", "ledger-aX.archived.jsonl", "notes.txt"] {
            fs::write(dir.path().join(other), "x").unwrap();
        }
        prune_archives(&RealFs, dir.path());
        let left = |n: u32| dir.path().join(format!("ledger-a{n}.archived.jsonl")).exists();
        assert!((81..=85).all(|n| !left(n)) && (86..=105).all(left));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 23);
    }
}
