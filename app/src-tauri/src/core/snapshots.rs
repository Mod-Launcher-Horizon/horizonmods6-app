//! Copies of the person's save folder. The folder is chosen by the person (The game keeps no fixed place for it), a copy is
//! taken before a launch with mods, and a copy can be put back. Nothing here may ever stop a launch: a failed copy is only
//! reported. Symlinks are never followed, and a restore replaces the folder only after the copy has been written.
use super::{Backend, Res};
use crate::error::invalid;
use hz_kernel::AppError;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

const DIR_KEY: &str = "saves.dir";
const KEEP_KEY: &str = "saves.keep";
const DEFAULT_KEEP: u32 = 5;
const MAX_KEEP: u32 = 20;
/// Saves are small. A folder above this is almost certainly the wrong one (the whole game, a drive).
const MAX_BYTES: u64 = 1 << 30;
const MAX_FILES: usize = 20_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub id: String,
    pub at: i64,
    pub label: String,
    pub bytes: u64,
    pub files: u32,
    #[serde(default)]
    fingerprint: u64,
    /// One more than the newest copy had when this one was made: the order of the copies, whatever the clock said. 0 in copies
    /// from before this was written down, which are ordered by their time.
    #[serde(default)]
    nth: u64,
}

/// The label of a copy the person asked for. Only they delete those.
/// The chosen folder that had nothing in it yet, so its first copy is still to be made.
const AWAITS_FIRST: &str = "saves_await_first";
const BY_HAND: &str = "Copy you made";
/// The copy taken the moment the folder is chosen: the progress as it was before any mod.
const FIRST: &str = "Your progress before mods";
/// A folder or archive the person dropped on the app. It is only kept as a copy; putting it back is a separate step.
const BROUGHT: &str = "Brought in by you";
/// The same, for a folder chosen after mods had already been played.
const CHOSEN: &str = "When you chose this folder";
const LAUNCH: &str = "Before a launch with mods";
const BEFORE_RESTORE: &str = "Before putting a copy back";
/// A copy whose `meta.json` cannot be read: who made it is not known, so it is never pruned.
const NO_DETAILS: &str = "A copy whose details were lost";

impl Snapshot {
    fn by_hand(&self) -> bool {
        [BY_HAND, FIRST, BROUGHT, CHOSEN, NO_DETAILS].contains(&self.label.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Saves {
    /// Empty until the person chooses the folder; then snapshots are off.
    pub dir: String,
    pub keep: u32,
    /// What the folder holds now; `None` when it is not set, missing or too big.
    pub bytes: Option<u64>,
    /// Newest first.
    pub snapshots: Vec<Snapshot>,
}

struct Scan {
    dirs: Vec<PathBuf>,
    links: Vec<PathBuf>,
    files: Vec<(PathBuf, u64, i64)>,
    bytes: u64,
}

fn io(what: &str, e: std::io::Error) -> AppError {
    AppError::new(hz_kernel::ErrorCode::Io, format!("{what}: {}", hz_kernel::io_message(&e)))
}

/// Windows moves no folder while another program has a file in it open. A virus scanner opens every file that was just copied, and
/// a backup or a sync program the saves, for a moment: that is waited for.
fn move_folder(from: &Path, to: &Path) -> Res<()> {
    hz_kernel::when_free(|| fs::rename(from, to)).map_err(|e| io("The folder could not be moved", e))
}

/// Walks `root` without following links; they are kept as links. Errors out on a folder that is too big to be a save folder.
fn scan(root: &Path) -> Res<Scan> {
    let mut out = Scan { dirs: Vec::new(), links: Vec::new(), files: Vec::new(), bytes: 0 };
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        for entry in fs::read_dir(root.join(&rel)).map_err(|e| io("Could not read the saves folder", e))? {
            let entry = entry.map_err(|e| io("Could not read the saves folder", e))?;
            let kind = entry.file_type().map_err(|e| io("Could not read the saves folder", e))?;
            let path = rel.join(entry.file_name());
            if kind.is_symlink() {
                out.links.push(path);
                continue;
            }
            if kind.is_dir() {
                out.dirs.push(path.clone());
                stack.push(path);
            } else if kind.is_file() {
                let meta = entry.metadata().map_err(|e| io("Could not read the saves folder", e))?;
                let mtime = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
                out.bytes += meta.len();
                out.files.push((path, meta.len(), mtime));
            }
            if out.bytes > MAX_BYTES || out.files.len() > MAX_FILES {
                return Err(invalid("That folder is too big for a save folder (over 1 GB or 20,000 files). Choose the folder that holds only the saves."));
            }
        }
    }
    out.files.sort();
    Ok(out)
}

/// FNV-1a over names, sizes and times: the same folder state gives the same number, so a launch with nothing new saved is not copied again.
fn fingerprint(s: &Scan) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut eat = |bytes: &[u8]| {
        for b in bytes {
            h ^= u64::from(*b);
            h = h.wrapping_mul(0x100000001b3);
        }
    };
    for path in &s.links {
        eat(path.to_string_lossy().as_bytes());
    }
    for (path, len, mtime) in &s.files {
        eat(path.to_string_lossy().as_bytes());
        eat(&len.to_le_bytes());
        eat(&mtime.to_le_bytes());
    }
    h
}

fn copy_into(s: &Scan, from: &Path, to: &Path) -> Res<()> {
    fs::create_dir_all(to).map_err(|e| io("Could not create the copy", e))?;
    for d in &s.dirs {
        fs::create_dir_all(to.join(d)).map_err(|e| io("Could not create the copy", e))?;
    }
    #[cfg(unix)]
    for l in &s.links {
        let there = fs::read_link(from.join(l)).map_err(|e| io(&format!("Could not copy {}", l.display()), e))?;
        std::os::unix::fs::symlink(there, to.join(l)).map_err(|e| io(&format!("Could not copy {}", l.display()), e))?;
    }
    for (f, _, _) in &s.files {
        fs::copy(from.join(f), to.join(f)).map_err(|e| io(&format!("Could not copy {}", f.display()), e))?;
        // On the disk before anything relies on it. A copy of a read-only file cannot be opened for writing: then the system decides when.
        if let Ok(file) = fs::OpenOptions::new().write(true).open(to.join(f)) {
            file.sync_all().map_err(|e| io(&format!("Could not copy {}", f.display()), e))?;
        }
    }
    Ok(())
}

/// On Windows a copy holds no links (making one can need administrator rights), so those of the folder that is replaced move
/// into the new one. What is there already stays.
fn carry_links(from: &Path, to: &Path) -> Res<()> {
    if cfg!(windows) {
        for l in scan(from)?.links {
            let there = to.join(&l);
            if fs::symlink_metadata(&there).is_err() {
                let failed = |e| io(&format!("Could not keep the link {}", l.display()), e);
                there.parent().map_or(Ok(()), fs::create_dir_all).map_err(failed)?;
                fs::rename(from.join(&l), &there).map_err(failed)?;
            }
        }
    }
    Ok(())
}

/// `saves.hz-old-170-0` for the folder `saves`: the names a restore uses beside the save folder.
fn beside(dir: &Path, mark: &str) -> Vec<PathBuf> {
    let (Some(parent), Some(name)) = (dir.parent(), dir.file_name()) else { return Vec::new() };
    let start = format!("{}.{mark}-", name.to_string_lossy());
    fs::read_dir(parent)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && e.file_name().to_string_lossy().strip_prefix(&start).is_some_and(valid_id))
        .map(|e| e.path())
        .collect()
}

/// An id is a time and a counter, nothing else: it becomes a folder name, so anything else is refused.
fn valid_id(id: &str) -> bool {
    let mut parts = id.splitn(2, '-');
    let (a, b) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let digits = |s: &str, max: usize| !s.is_empty() && s.len() <= max && s.bytes().all(|c| c.is_ascii_digit());
    digits(a, 12) && digits(b, 3)
}

/// The counter after the dash.
fn seq(id: &str) -> u32 {
    id.rsplit('-').next().and_then(|n| n.parse().ok()).unwrap_or(0)
}

impl Backend {
    fn snapshots_root(&self) -> PathBuf {
        self.dirs.root.join("snapshots")
    }

    /// Makes the shared save folder the one snapshots copy, unless the person already chose another.
    pub(crate) fn saves_adopt(&self, dir: &Path) {
        if self.saves_dir().is_none() {
            let _ = self.set_kv(DIR_KEY, &dir.to_string_lossy());
            self.first_copy_or_say();
        }
    }

    /// The save folder a core names, as the one snapshots copy, unless the person ever chose one or switched copies off.
    pub(crate) fn saves_adopt_from_core(&self, dir: &Path) {
        if self.kv(DIR_KEY).is_none()
            && let Ok(dir) = self.save_folder(dir)
        {
            let _ = self.set_kv(DIR_KEY, &dir.to_string_lossy());
            self.first_copy_or_say();
        }
    }

    /// Whether this can be the folder snapshots copy, and put copies back in place of. Returns
    /// the real folder when a link was given: putting a copy back would otherwise replace the link.
    pub(crate) fn save_folder(&self, path: &Path) -> Res<PathBuf> {
        let real = if cfg!(windows) { None } else { path.canonicalize().ok().filter(|_| path.is_absolute()) };
        let path = real.as_deref().unwrap_or(path);
        let meta = fs::symlink_metadata(path).map_err(|_| invalid("That folder does not exist."))?;
        if !path.is_absolute() || !meta.is_dir() || meta.file_type().is_symlink() {
            return Err(invalid("Choose a real folder."));
        }
        if path.parent().is_none() {
            return Err(invalid("Choose the folder that holds the saves, not a whole drive."));
        }
        let own = if cfg!(windows) { None } else { self.dirs.root.canonicalize().ok() };
        let own = own.as_deref().unwrap_or(&self.dirs.root);
        if own.starts_with(path) || path.starts_with(own) {
            return Err(invalid("That folder holds HorizonMods' own files. Choose the game's save folder."));
        }
        scan(path).map(|_| path.to_owned())
    }

    /// How many files and bytes a folder that can be chosen holds.
    pub(crate) fn save_folder_size(&self, path: &Path) -> Option<(u32, u64)> {
        let real = self.save_folder(path).ok()?;
        scan(&real).ok().map(|s| (s.files.len() as u32, s.bytes))
    }

    fn saves_dir(&self) -> Option<PathBuf> {
        self.kv(DIR_KEY).filter(|d| !d.is_empty()).map(PathBuf::from)
    }

    fn saves_keep(&self) -> u32 {
        self.kv(KEEP_KEY).and_then(|k| k.parse().ok()).filter(|k| (1..=MAX_KEEP).contains(k)).unwrap_or(DEFAULT_KEEP)
    }

    fn snapshot_list(&self) -> Vec<Snapshot> {
        let mut out: Vec<Snapshot> = fs::read_dir(self.snapshots_root())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let id = e.file_name().to_string_lossy().into_owned();
                let details = fs::read(e.path().join("meta.json")).ok()?;
                let s = serde_json::from_slice(&details).ok().or_else(|| {
                    let s = scan(&e.path().join("data")).ok()?;
                    Some(Snapshot { id: id.clone(), at: id.split('-').next()?.parse().ok()?, label: NO_DETAILS.to_owned(), bytes: s.bytes, files: s.files.len() as u32, fingerprint: 0, nth: 0 })
                })?;
                (valid_id(&id) && s.id == id).then_some(s)
            })
            .collect();
        out.sort_by_key(|s| std::cmp::Reverse((s.nth, s.at, seq(&s.id))));
        out
    }

    pub fn saves_get(&self) -> Res<Saves> {
        let dir = self.saves_dir();
        let bytes = dir.as_ref().filter(|d| d.is_dir()).and_then(|d| scan(d).ok()).map(|s| s.bytes);
        Ok(Saves { dir: dir.map(|d| d.to_string_lossy().into_owned()).unwrap_or_default(), keep: self.saves_keep(), bytes, snapshots: self.snapshot_list() })
    }

    /// An empty `dir` turns snapshots off (the copies already taken stay).
    pub fn saves_set(&self, dir: &str, keep: u32) -> Res<Saves> {
        if !(1..=MAX_KEEP).contains(&keep) {
            return Err(invalid(format!("Keep between 1 and {MAX_KEEP} copies.")));
        }
        let dir = dir.trim();
        if dir.is_empty() {
            self.set_kv(DIR_KEY, "")?;
        } else {
            let dir = self.save_folder(Path::new(dir))?;
            self.set_kv(DIR_KEY, &dir.to_string_lossy())?;
        }
        self.set_kv(KEEP_KEY, &keep.to_string())?;
        self.prune(None);
        self.saves_get()
    }

    /// Copies the save folder. `automatic` copies skip a folder that has not changed since the newest copy.
    fn take_snapshot(&self, label: &str, automatic: bool) -> Res<Option<Snapshot>> {
        let dir = self.saves_dir().ok_or_else(|| invalid("Choose the save folder first."))?;
        if !dir.is_dir() {
            return Err(invalid("The save folder is gone. Choose it again."));
        }
        let s = scan(&dir)?;
        let print = fingerprint(&s);
        if automatic && self.snapshot_list().first().is_some_and(|n| n.fingerprint == print) {
            return Ok(None);
        }
        self.store(&s, &dir, label, print).map(Some)
    }

    /// Writes the files of `s`, found under `from`, as one more copy.
    fn store(&self, s: &Scan, from: &Path, label: &str, print: u64) -> Res<Snapshot> {
        let root = self.snapshots_root();
        fs::create_dir_all(&root).map_err(|e| io("Could not create the snapshot folder", e))?;
        let at = self.now();
        let all = self.snapshot_list();
        let nth = all.iter().map(|x| x.nth).max().unwrap_or(0) + 1;
        // the counter keeps two copies of one second apart
        let next = all.iter().filter(|x| x.at == at).map(|x| seq(&x.id) + 1).max().unwrap_or(0);
        if next > 999 {
            return Err(invalid("Too many copies in one second."));
        }
        let id = format!("{at}-{next}");
        let tmp = root.join(format!("{id}.tmp"));
        let _ = fs::remove_dir_all(&tmp);
        let made = Snapshot { id: id.clone(), at, label: label.to_owned(), bytes: s.bytes, files: s.files.len() as u32, fingerprint: print, nth };
        let built = copy_into(s, from, &tmp.join("data")).and_then(|()| {
            let details = serde_json::to_vec(&made).map_err(|e| invalid(e.to_string()))?;
            fs::File::create(tmp.join("meta.json")).and_then(|mut f| f.write_all(&details).and_then(|()| f.sync_all())).map_err(|e| io("Could not write the copy", e))
        });
        if let Err(e) = built.and_then(|()| fs::rename(&tmp, root.join(&id)).map_err(|e| io("Could not finish the copy", e))) {
            let _ = fs::remove_dir_all(&tmp);
            return Err(e);
        }
        Ok(made)
    }

    /// Removes the oldest automatic copies beyond `keep`, never `spare` and never one the person made: backing up before
    /// trying a risky mod is exactly when that copy must still be there after a few launches.
    fn prune(&self, spare: Option<&str>) {
        let keep = self.saves_keep() as usize;
        let all = self.snapshot_list();
        // what was there before the last "put back" is the way out of putting back the wrong one
        let undo = all.iter().find(|s| s.label == BEFORE_RESTORE).map(|s| s.id.clone());
        for old in all.into_iter().filter(|s| !s.by_hand()).skip(keep) {
            if Some(old.id.as_str()) != spare && Some(&old.id) != undo.as_ref() {
                let _ = fs::remove_dir_all(self.snapshots_root().join(&old.id));
            }
        }
        // copies that were never finished
        for e in fs::read_dir(self.snapshots_root()).into_iter().flatten().flatten() {
            if e.file_name().to_string_lossy().ends_with(".tmp") {
                let _ = fs::remove_dir_all(e.path());
            }
        }
    }

    /// Chooses the folder and copies it at once, so there is a copy before the first mod is ever on.
    pub fn saves_protect(&self, dir: &str) -> Res<Saves> {
        if dir.trim().is_empty() {
            return Err(invalid("Choose the save folder first."));
        }
        self.saves_set(dir, self.saves_keep())?;
        self.first_copy()?;
        if let Some(l) = self.saves_dir().filter(|_| cfg!(windows)).and_then(|d| scan(&d).ok()).and_then(|s| s.links.into_iter().next()) {
            self.notice("saves", &format!("{} in your save folder is a link to another place. What is behind it is not copied; putting a copy back leaves it as it is.", l.display()));
        }
        self.saves_get()
    }

    /// A copy that is never pruned, of the folder as it was when it became the save folder.
    fn first_copy(&self) -> Res<()> {
        let s = self.saves_dir().and_then(|d| scan(&d).ok());
        let print = s.as_ref().map(fingerprint);
        let all = self.snapshot_list();
        if s.as_ref().is_some_and(|s| s.files.is_empty()) {
            self.set_kv(AWAITS_FIRST, &self.kv(DIR_KEY).unwrap_or_default())?;
        }
        // nothing saved yet is nothing to copy, and the same progress is not kept twice
        if s.is_some_and(|s| !s.files.is_empty()) && !all.iter().any(|c| c.by_hand() && Some(c.fingerprint) == print) {
            self.take_snapshot(if all.iter().any(|c| c.label == LAUNCH) { CHOSEN } else { FIRST }, false)?;
        }
        Ok(())
    }

    fn first_copy_or_say(&self) {
        if let Err(e) = self.first_copy() {
            self.notice("saves", &format!("Your saves were not copied: {}", e.message));
        }
    }

    /// Keeps a folder or `.zip` of saves as a copy. The game's own save folder is not touched: putting the copy back is its own
    /// step, which asks first and copies the current saves.
    pub fn saves_import(&self, path: &str) -> Res<Saves> {
        let path = Path::new(path);
        let meta = fs::symlink_metadata(path).map_err(|_| invalid("That file or folder does not exist."))?;
        let zipped = meta.is_file() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
        if !path.is_absolute() || !(meta.is_dir() || zipped) {
            return Err(invalid("Drop the folder that holds your saves, or a .zip of it."));
        }
        let stage = self.dirs.root.join("saves-import.tmp");
        let _ = fs::remove_dir_all(&stage);
        let done = self.saves_take_in(path, zipped.then_some(stage.as_path()));
        let _ = fs::remove_dir_all(&stage);
        done?;
        self.saves_get()
    }

    /// Whether the one folder at the top of an archive is just what was zipped, not part of the saves. A folder the save folder
    /// itself holds (one per account, say) is part of them; with no save folder yet, only an obvious name is taken for a wrapper.
    fn is_wrapper(&self, name: &std::ffi::OsStr, zip: &Path) -> bool {
        let n = name.to_string_lossy().to_lowercase();
        // one folder per account, named by its number: part of the saves wherever they go
        if n.len() >= 6 && n.chars().all(|c| c.is_ascii_hexdigit()) && n.chars().any(|c| c.is_ascii_digit()) {
            return false;
        }
        match self.saves_dir() {
            Some(d) => !d.join(name).is_dir(),
            None => zip.file_stem().is_some_and(|s| s.to_string_lossy().to_lowercase() == n) || ["save", "saves", "savedata", "savegame", "savegames", "saved games", "current"].contains(&n.as_str()),
        }
    }

    fn saves_take_in(&self, path: &Path, stage: Option<&Path>) -> Res<()> {
        let mut from = path.to_owned();
        if let Some(stage) = stage {
            super::port_install::unpack_zip_within(path, stage, MAX_BYTES, MAX_FILES)?;
            from = stage.to_owned();
            // an archive of a folder holds that folder: its content is what is wanted
            let inside: Vec<_> = fs::read_dir(stage).map_err(|e| io("Could not read the archive", e))?.flatten().collect();
            if let [only] = inside.as_slice()
                && only.file_type().is_ok_and(|t| t.is_dir())
                // a folder the save folder itself holds (one per account, say) is part of the saves, not a wrapper
                && self.is_wrapper(&only.file_name(), path)
            {
                from = only.path();
            }
        } else if from.starts_with(&self.dirs.root) || self.dirs.root.starts_with(&from) {
            return Err(invalid("That folder holds HorizonMods' own files. Drop the folder with the saves."));
        }
        // an export brought back: the saves that were current are what is wanted
        let entries: Vec<_> = fs::read_dir(&from).map_err(|e| io("Could not read that folder", e))?.flatten().map(|e| e.file_name()).collect();
        if !entries.is_empty() && entries.iter().all(|n| n == "current" || n == "copies") {
            if !from.join("current").is_dir() {
                return Err(invalid("This export has only older copies. Drop one of the folders inside its copies folder."));
            }
            from = from.join("current");
        }
        let s = scan(&from)?;
        if !s.links.is_empty() {
            return Err(invalid("That folder holds links to other places. Drop a folder with the save files themselves."));
        }
        if s.files.is_empty() {
            return Err(invalid("There are no files in it."));
        }
        self.store(&s, &from, BROUGHT, fingerprint(&s))?;
        Ok(())
    }

    /// Writes the current saves and every copy into a new folder under `to`, for keeping outside HorizonMods (before it is
    /// removed, or when moving to another computer). Returns that folder.
    pub fn saves_export(&self, to: &str) -> Res<String> {
        let to = Path::new(to);
        if !to.is_absolute() || !to.is_dir() {
            return Err(invalid("Choose a folder to export into."));
        }
        let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_owned());
        let target = real(to);
        let dir = self.saves_dir().filter(|d| d.is_dir());
        if target.starts_with(real(&self.dirs.root)) || dir.as_deref().is_some_and(|d| target.starts_with(real(d))) {
            return Err(invalid("Choose a folder outside HorizonMods' own files and outside the save folder."));
        }
        let copies = self.snapshot_list();
        if dir.is_none() && copies.is_empty() {
            return Err(invalid("There is nothing to export yet: no save folder is chosen and there are no copies."));
        }
        let out = to.join(format!("HorizonMods-saves-{}", self.now()));
        fs::create_dir(&out).map_err(|e| io("Could not create the export folder", e))?;
        let done = (|| {
            if let Some(dir) = &dir {
                copy_into(&scan(dir)?, dir, &out.join("current"))?;
            }
            for c in &copies {
                let data = self.snapshots_root().join(&c.id).join("data");
                copy_into(&scan(&data)?, &data, &out.join("copies").join(&c.id))?;
            }
            Ok(())
        })();
        if let Err(e) = done {
            let _ = fs::remove_dir_all(&out);
            return Err(e);
        }
        Ok(out.to_string_lossy().into_owned())
    }

    pub fn snapshot_now(&self) -> Res<Saves> {
        self.take_snapshot(BY_HAND, false)?;
        self.prune(None);
        self.saves_get()
    }

    /// Before a launch with mods. Best effort: whatever goes wrong is reported and the launch goes on.
    pub(crate) fn snapshot_before_launch(&self) {
        if self.saves_dir().is_none() {
            return;
        }
        // a folder that was still empty when chosen gets its one kept copy as soon as there is something in it
        let dir = self.kv(DIR_KEY).unwrap_or_default();
        let first = self.kv(AWAITS_FIRST).as_deref() == Some(dir.as_str());
        // nothing in it yet: an empty copy would use up the one that is kept
        if first && self.saves_dir().and_then(|d| scan(&d).ok()).is_some_and(|s| s.files.is_empty()) {
            return;
        }
        match self.take_snapshot(if first { FIRST } else { LAUNCH }, true) {
            Ok(Some(_)) => {
                if first {
                    let _ = self.set_kv(AWAITS_FIRST, "");
                }
                self.prune(None);
            }
            Ok(None) => {}
            Err(e) => self.notice("saves", &format!("Your saves were not copied before the launch: {}", e.message)),
        }
    }

    /// Finishes or takes back a restore that was cut off (a crash, no power) between its two renames, when no save folder is in
    /// its place. The new copy is only complete once the old folder has been moved, so with both there the new one goes in.
    pub(crate) fn recover_saves(&self) {
        let Some(dir) = self.saves_dir() else { return };
        let (new, old) = (beside(&dir, "hz-new"), beside(&dir, "hz-old"));
        if new.is_empty() && old.is_empty() {
            return;
        }
        if dir.exists() {
            if old.is_empty() {
                // cut off while the copy was still being written: the saves were never touched
                new.iter().for_each(|p| drop(fs::remove_dir_all(p)));
            } else if new.is_empty() {
                // the copy was in place, only the old folder was left; it is also in the list of copies
                old.iter().for_each(|p| drop(fs::remove_dir_all(p)));
            } else {
                // something made a new save folder meanwhile: which one is wanted is the person's choice
                self.notice("saves", &format!("Putting a copy of your saves back was interrupted, and the game has made a new save folder since. Your earlier saves are in {}. Nothing was deleted.", old[0].display()));
            }
            return;
        }
        let (from, text) = match (new.first(), old.first()) {
            (Some(n), Some(_)) => (n, "Putting a copy of your saves back was interrupted. It is finished now."),
            (None, Some(o)) => (o, "Putting a copy of your saves back was interrupted. Your saves are as they were before."),
            _ => return, // no folder was there before; the copy may not be complete, and it can be put back again
        };
        let carried = if new.first() == Some(from) { carry_links(&old[0], from) } else { Ok(()) };
        match carried.and_then(|()| fs::rename(from, &dir).map_err(|e| io("The folder could not be moved", e))) {
            Ok(()) => {
                if new.first() == Some(from) {
                    old.iter().for_each(|p| drop(fs::remove_dir_all(p)));
                }
                self.notice("saves", text);
            }
            Err(e) => self.notice("saves", &format!("Putting a copy of your saves back was interrupted, and it could not be finished ({}). Your saves are in {}.", e.message, from.display())),
        }
    }

    pub fn snapshot_delete(&self, id: &str) -> Res<Saves> {
        if !valid_id(id) {
            return Err(invalid("No such copy."));
        }
        let path = self.snapshots_root().join(id);
        if !path.join("meta.json").is_file() {
            return Err(invalid("No such copy."));
        }
        fs::remove_dir_all(&path).map_err(|e| io("Could not delete the copy", e))?;
        self.saves_get()
    }

    /// Puts a copy back. The current folder is copied first, and the swap happens only after the copy is fully written.
    pub fn snapshot_restore(&self, id: &str) -> Res<Saves> {
        if !valid_id(id) {
            return Err(invalid("No such copy."));
        }
        let data = self.snapshots_root().join(id).join("data");
        if !data.is_dir() || !self.snapshots_root().join(id).join("meta.json").is_file() {
            return Err(invalid("No such copy."));
        }
        let dir = self.saves_dir().ok_or_else(|| invalid("Choose the save folder first."))?;
        self.require_game_stopped()?;
        if dir.is_dir() {
            self.take_snapshot(BEFORE_RESTORE, false).map_err(|e| invalid(format!("Nothing was changed: the current saves could not be copied first. {}", e.message)))?;
        }
        let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let (staging, old) = (dir.with_file_name(format!("{name}.hz-new-{id}")), dir.with_file_name(format!("{name}.hz-old-{id}")));
        let _ = fs::remove_dir_all(&staging);
        let src = scan(&data)?;
        if let Err(e) = copy_into(&src, &data, &staging) {
            let _ = fs::remove_dir_all(&staging);
            return Err(invalid(format!("Nothing was changed. {}", e.message)));
        }
        let had = dir.is_dir();
        if had {
            let _ = fs::remove_dir_all(&old);
            if let Err(e) = move_folder(&dir, &old) {
                let _ = fs::remove_dir_all(&staging);
                return Err(invalid(format!("Nothing was changed. {}. Close anything that uses the save folder, then try again.", e.message)));
            }
        }
        let carried = if had { carry_links(&old, &staging) } else { Ok(()) };
        if let Err(e) = carried.and_then(|()| move_folder(&staging, &dir)) {
            if had {
                let _ = carry_links(&staging, &old);
                let _ = move_folder(&old, &dir);
            }
            let _ = fs::remove_dir_all(&staging);
            return Err(invalid(format!("Nothing was changed: the copy could not be put in place ({}).", e.message)));
        }
        if had {
            let _ = fs::remove_dir_all(&old);
        }
        self.prune(Some(id));
        self.saves_get()
    }
}
