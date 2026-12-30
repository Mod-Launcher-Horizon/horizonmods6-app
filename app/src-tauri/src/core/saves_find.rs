//! Helps the person find the save folder. No path is known in advance: the person saves in the game, and this looks for a
//! folder with "save" in its name, or a save file, that changed in the last half hour. It only reads names and times, nothing
//! leaves the computer, and nothing is chosen without the person.
use super::Backend;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

const RECENT: Duration = Duration::from_secs(30 * 60);
/// A Proton prefix inside Steam's library is this deep.
const MAX_DEPTH: usize = 16;
const MAX_ENTRIES: usize = 600_000;
const MAX_TIME: Duration = Duration::from_secs(15);
const MAX_FOUND: usize = 6;
/// Without a time limit other programs' "save" folders turn up too, so more are shown for the person to pick from.
const MAX_DETECTED: usize = 12;
/// Folders that change all the time and never hold a game's saves.
const SKIP: [&str; 24] = [
    "cache", "caches", "gpucache", "code cache", "shadercache", "temp", "tmp", "trash", "logs", "node_modules", ".git", "target", "windows", "program files", "program files (x86)", "common",
    "mozilla", "google", "chromium", "bravesoftware", "microsoft", "discord", "flatpak", "containers",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub dir: String,
    /// Unix time of the newest file in it.
    pub changed_at: i64,
    /// What the folder holds, so the person can tell several apart.
    pub files: u32,
    pub bytes: u64,
}

fn says_save(name: &str) -> bool {
    name.to_lowercase().contains("save")
}

fn is_save_file(name: &str) -> bool {
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e).to_lowercase();
    ext.starts_with("sav") || ext == "sgd" || says_save(name)
}

/// The folder to offer for a changed file: the nearest one above it that is called something with "save" (slots often have
/// folders of their own), or the one it is in when the file itself looks like a save. Never `root` itself: that can be
/// "Saved Games", which holds the saves of every game.
fn folder_for(root: &Path, file: &Path) -> Option<PathBuf> {
    let parent = file.parent()?;
    let named = parent.ancestors().take_while(|a| *a != root).find(|a| a.file_name().is_some_and(|n| says_save(&n.to_string_lossy()) && !n.eq_ignore_ascii_case("saved games")));
    let own = || (parent != root && (is_save_file(&file.file_name()?.to_string_lossy()) || says_save(&root.to_string_lossy()))).then(|| parent.to_path_buf());
    named.map(Path::to_path_buf).or_else(own)
}

/// Folders under `roots` with a save changed since `since`, newest first.
pub(crate) fn find(roots: &[PathBuf], own: &Path, since: SystemTime) -> Vec<Found> {
    let start = Instant::now();
    let mut seen = 0;
    let mut found: BTreeMap<PathBuf, i64> = BTreeMap::new();
    let mut visited = std::collections::HashSet::new();
    for root in roots {
        let mut stack = vec![(root.clone(), 0)];
        while let Some((dir, depth)) = stack.pop() {
            if dir == own || !visited.insert(dir.clone()) {
                continue;
            }
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                seen += 1;
                if seen > MAX_ENTRIES || start.elapsed() > MAX_TIME {
                    return newest(found);
                }
                // links are not followed: a Proton prefix links the whole disk
                let Ok(kind) = e.file_type() else { continue };
                if kind.is_dir() {
                    if depth < MAX_DEPTH && !SKIP.contains(&e.file_name().to_string_lossy().to_lowercase().as_str()) {
                        stack.push((e.path(), depth + 1));
                    }
                } else if kind.is_file()
                    && let Some(at) = e.metadata().ok().and_then(|m| m.modified().ok()).filter(|t| *t >= since)
                    && let Some(folder) = folder_for(root, &e.path())
                {
                    let at = at.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
                    let newest = found.entry(folder).or_insert(at);
                    *newest = at.max(*newest);
                }
            }
        }
    }
    newest(found)
}

fn newest(found: BTreeMap<PathBuf, i64>) -> Vec<Found> {
    let mut out: Vec<Found> = found.into_iter().map(|(d, changed_at)| Found { dir: d.to_string_lossy().into_owned(), changed_at, files: 0, bytes: 0 }).collect();
    out.sort_by_key(|f| std::cmp::Reverse(f.changed_at));
    out
}

/// Where programs of this system keep what belongs to the person.
fn usual_places() -> Vec<PathBuf> {
    let set = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let mut out = Vec::new();
    if cfg!(windows) {
        if let Some(home) = set("USERPROFILE") {
            out.extend(["Saved Games", "Documents", "OneDrive\\Documents", "AppData\\LocalLow"].map(|d| home.join(d)));
        }
        out.extend(set("LOCALAPPDATA"));
        out.extend(set("APPDATA"));
        out.extend(set("PUBLIC").map(|p| p.join("Documents")));
    } else if let Some(home) = set("HOME") {
        // the Documents folder has a name in the person's language
        let dirs = std::fs::read_to_string(home.join(".config/user-dirs.dirs")).unwrap_or_default();
        out.extend(dirs.lines().filter_map(|l| l.strip_prefix("XDG_DOCUMENTS_DIR=\"$HOME/")).map(|d| home.join(d.trim_end_matches('"'))).filter(|d| *d != home));
        out.extend([".local/share", ".config", "Games", ".wine", ".var/app"].map(|d| home.join(d)));
    }
    out
}

impl Backend {
    /// Possible save folders, newest first; empty when nothing was saved in the last half hour.
    pub fn saves_find(&self) -> Vec<Found> {
        let since = SystemTime::now().checked_sub(RECENT).unwrap_or(SystemTime::UNIX_EPOCH);
        self.saves_look(since, MAX_FOUND)
    }

    /// The same search with no time limit, for someone who arrives with old progress and has not just saved.
    pub fn saves_detect(&self) -> Vec<Found> {
        self.saves_look(SystemTime::UNIX_EPOCH, MAX_DETECTED)
    }

    fn saves_look(&self, since: SystemTime, max: usize) -> Vec<Found> {
        let mut roots: Vec<PathBuf> = Vec::new();
        roots.extend(self.active_install().ok().map(|i| i.raw.root));
        roots.extend(Path::new(&self.launcher_get().exe).parent().filter(|p| p.is_absolute() && p.parent().is_some()).map(Path::to_path_buf));
        roots.extend(usual_places());
        // only folders that can be chosen
        find(&roots, &self.dirs.root, since)
            .into_iter()
            .filter_map(|f| {
                let (files, bytes) = self.save_folder_size(Path::new(&f.dir))?;
                Some(Found { files, bytes, ..f })
            })
            .take(max)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_folder_with_a_fresh_save_and_nothing_else() {
        let t = tempfile::tempdir().unwrap();
        let docs = t.path().join("Documents");
        let put = |p: &str| {
            let f = docs.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, b"x").unwrap();
        };
        put("Maker/Game/saves/slot1/data.bin");
        put("Maker/Other/progress.sav");
        put("letters/today.txt");
        put("Cache/saves/a.bin");
        put("own/saves/a.bin");
        put("loose.sav"); // Documents itself is never offered
        let roots = [docs.clone(), docs.clone()];
        let mut dirs: Vec<_> = find(&roots, &docs.join("own"), SystemTime::now() - RECENT).into_iter().map(|f| f.dir).collect();
        dirs.sort();
        assert_eq!(dirs, [docs.join("Maker").join("Game").join("saves"), docs.join("Maker").join("Other")].map(|d| d.to_string_lossy().into_owned()));
        assert!(find(&roots, t.path(), SystemTime::now() + RECENT).is_empty(), "old saves are not offered");
    }

    #[test]
    fn a_game_in_saved_games_is_offered_by_its_own_folder() {
        let root = Path::new("/u/Saved Games");
        assert_eq!(folder_for(root, Path::new("/u/Saved Games/Maker/slot.bin")), Some("/u/Saved Games/Maker".into()));
        assert_eq!(folder_for(root, Path::new("/u/Saved Games/slot.bin")), None);
        assert_eq!(folder_for(Path::new("/p"), Path::new("/p/Saved Games/Maker/slot.sav")), Some("/p/Saved Games/Maker".into()));
    }
}
