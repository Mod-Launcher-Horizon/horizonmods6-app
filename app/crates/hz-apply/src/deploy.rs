use crate::ledger::{self, Method, ModRef, Record};
use crate::lock::InstallLock;
use crate::stage::sha256_of;
use crate::{ApplyError, Fs, IoContext, Plan, RealFs, Result, SafePath};
use hz_kernel::{CancelToken, Clock, EventSink, Progress};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

const BACKUP_DIR: &str = ".hz-backup";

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

/// Undoes everything the ledger records, newest first, then archives the ledger. Every step is
/// decided from what is on disk, so running it again after a crash is safe.
fn undo(fs_: &dyn Fs, state_dir: &Path, now: i64) -> Result<usize> {
    let path = ledger::path_in(state_dir);
    let records = ledger::read(&path)?;
    let Some(Record::Begin { id, game_root, .. }) = records.iter().find(|r| matches!(r, Record::Begin { .. })).cloned() else {
        // Nothing durable was ever recorded, so nothing was changed.
        if path.exists() {
            fs_.remove_file(&path).ctx(|| format!("remove {}", path.display()))?;
        }
        return Ok(0);
    };
    if !matches!(records.last(), Some(Record::ResetBegin { .. })) {
        ledger::append(fs_, &path, &Record::ResetBegin { ts: now }, true)?;
    }
    // Once a backup has been moved back, the file at its dest is the user's original and must survive
    // a repeated undo, even though the `Place` record that preceded it is still in the ledger.
    let held_by_dest: std::collections::HashMap<&SafePath, PathBuf> =
        records.iter().filter_map(|r| if let Record::Backup { dest, backup, .. } = r { Some((dest, backup.join_to(&game_root))) } else { None }).collect();
    let mut undone = 0;
    for rec in records.iter().rev() {
        match rec {
            Record::Place { dest } => {
                let p = dest.join_to(&game_root);
                let original_back = held_by_dest.get(dest).is_some_and(|h| !h.exists());
                if !original_back && fs::symlink_metadata(&p).is_ok_and(|m| m.is_file()) {
                    fs_.remove_file(&p).ctx(|| format!("remove {}", p.display()))?;
                    undone += 1;
                }
            }
            Record::Backup { dest, backup, .. } => {
                let (orig, held) = (dest.join_to(&game_root), backup.join_to(&game_root));
                if held.exists() {
                    // The ledger owns this path: whatever sits there now is not the user's original.
                    if fs::symlink_metadata(&orig).is_ok_and(|m| m.is_file()) {
                        fs_.remove_file(&orig).ctx(|| format!("remove {}", orig.display()))?;
                    }
                    fs_.rename(&held, &orig).ctx(|| format!("restore {}", orig.display()))?;
                    undone += 1;
                }
            }
            Record::Mkdir { path: dir } => {
                let p = dir.join_to(&game_root);
                if fs::read_dir(&p).is_ok_and(|mut it| it.next().is_none()) {
                    fs_.remove_dir(&p).ctx(|| format!("remove {}", p.display()))?;
                }
            }
            Record::Begin { .. } | Record::Placed { .. } | Record::Commit { .. } | Record::ResetBegin { .. } => {}
        }
    }
    let archived = state_dir.join(format!("ledger-{id}.archived.jsonl"));
    fs_.rename(&path, &archived).ctx(|| format!("archive ledger to {}", archived.display()))?;
    Ok(undone)
}

/// Emergency reset: returns the game folder to its pre-apply state using only the Ledger in
/// `state_dir`. No database, manifest or staging directory is consulted.
pub fn reset_to_stock(state_dir: &Path, probe: &dyn RunningProbe, fs_: &dyn Fs, clock: &dyn Clock) -> Result<usize> {
    if probe.is_running() {
        return Err(ApplyError::GameRunning);
    }
    let _lock = InstallLock::acquire(state_dir)?;
    undo(fs_, state_dir, clock.now_unix())
}

impl Deployer {
    pub fn new(game_root: &Path, state_dir: &Path, probe: Box<dyn RunningProbe>, clock: Arc<dyn Clock>) -> Self {
        Self { game_root: game_root.to_path_buf(), state_dir: state_dir.to_path_buf(), fs: Box::new(RealFs), probe, clock }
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

    pub fn reset_to_stock(&self) -> Result<usize> {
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
        undo(self.fs.as_ref(), &self.state_dir, now)?;
        match self.apply_locked(plan, sink, cancel, now) {
            Ok(r) => Ok(r),
            Err(e) => {
                if let Err(re) = undo(self.fs.as_ref(), &self.state_dir, now) {
                    sink.log(&format!("rollback incomplete ({re}); run recover"));
                }
                Err(e)
            }
        }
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
            // Links are free and instant; copying is the fallback for other volumes and FAT.
            let method = if fs_.hard_link(&f.src, &target).is_ok() {
                linked += 1;
                Method::Link
            } else {
                fs_.copy(&f.src, &target).ctx(|| format!("copy {} -> {}", f.src.display(), target.display()))?;
                Method::Copy
            };
            let m = fs::metadata(&target).ctx(|| format!("stat {}", target.display()))?;
            ledger::append(fs_, &lpath, &Record::Placed { dest: f.dest.clone(), src: f.src.clone(), method, size: m.len(), mtime_ms: meta_mtime_ms(&m) }, false)?;
        }
        ledger::append(fs_, &lpath, &Record::Commit { ts: now, files: plan.files.len() }, true)?;
        Ok(ApplyReport { id, placed: plan.files.len(), linked, backed_up })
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
