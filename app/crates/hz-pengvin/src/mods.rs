//! The mods folder PengVIn is given for a run HorizonMods starts. It holds the plugins of the request and is `mods` beside
//! this program, apart from the folder the person fills in PengVIn's own launcher: what HorizonMods switches on is what loads.
//!
//! PengVIn wants each mod as a package folder (with a `mod.toml`) or a loose `.so` directly in its mods folder, takes no links,
//! and keeps mods' settings and data in `.pengvin` there. So plugins are copied in, `.pengvin` stays from run to run, and only
//! what an earlier run copied (it has a stamp in `.horizon`) is ever removed.
use crate::request::Plugin;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::{fs, io};

const STAMPS: &str = ".horizon";
/// PengVIn writes here what each library did at the last start: `loaded|failed <TAB> time <TAB> path [<TAB> why]`.
const LAST_LOAD: &str = ".last-load";

pub struct Mods {
    root: PathBuf,
    /// Per plugin of the request: its mod, and its name in the folder or why it is not there.
    placed: Vec<(String, Result<String, String>)>,
}

/// Where one plugin comes from, and PengVIn's id for it.
struct Source {
    from: PathBuf,
    /// The name in the mods folder.
    name: String,
    id: String,
}

impl Source {
    fn of(file: &Path, game: &Path) -> Result<Self, String> {
        if file.extension().is_none_or(|e| e != "so") {
            return Err("PengVIn loads only mods made for Linux (.so), and this one is made for Windows.".to_owned());
        }
        let text = |p: Option<&std::ffi::OsStr>| p.and_then(|s| s.to_str()).filter(|s| !s.starts_with('.') && !s.contains('\\')).map(str::to_owned);
        let bad = "Its name cannot be used by PengVIn.";
        // the folders all mods share are nobody's package
        let own = file.parent().filter(|d| *d != game && *d != game.join("horizon/plugins") && d.join("mod.toml").is_file());
        if let Some(dir) = own {
            let id = text(dir.file_name()).ok_or(bad)?;
            return Ok(Self { from: dir.to_owned(), name: id.clone(), id });
        }
        Ok(Self { from: file.to_owned(), name: text(file.file_name()).ok_or(bad)?, id: text(file.file_stem()).ok_or(bad)? })
    }
}

impl Mods {
    /// Makes the folder hold exactly these plugins, all switched on. One that cannot be used does not stop the rest.
    pub fn prepare(root: PathBuf, game: &Path, plugins: &[Plugin]) -> io::Result<Self> {
        fs::create_dir_all(root.join(STAMPS))?;
        let mut taken: HashMap<String, PathBuf> = HashMap::new();
        let mut names = HashSet::new();
        let mut placed = Vec::new();
        for plugin in plugins {
            let result = Source::of(&plugin.file, game).and_then(|s| {
                match taken.get(&s.id) {
                    // two libraries of one package are one mod to PengVIn
                    Some(from) if *from == s.from => return Ok(s.name),
                    Some(_) => return Err(format!("Another mod that is on is also called {} in PengVIn. Only the first was loaded.", s.id)),
                    None => {}
                }
                put(&root, &s).map_err(|e| format!("It could not be copied to PengVIn's mods: {e}"))?;
                taken.insert(s.id, s.from);
                names.insert(s.name.clone());
                Ok(s.name)
            });
            placed.push((plugin.mod_id.clone(), result));
        }
        for entry in fs::read_dir(root.join(STAMPS))? {
            let name = entry?.file_name();
            if name.to_str().is_none_or(|n| !names.contains(n)) {
                remove(&root.join(&name))?;
                fs::remove_file(root.join(STAMPS).join(&name))?;
            }
        }
        // PengVIn's record of what is on. Anything that is not in it stays off unless its own mod.toml says otherwise.
        let on: String = taken.keys().map(|id| format!("{} = true\n", serde_json::Value::from(id.as_str()))).collect();
        write(&root.join(".pengvin/state.toml"), &format!("[enabled]\n{on}"))?;
        remove(&root.join(LAST_LOAD))?;
        Ok(Self { root, placed })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Whether PengVIn has loaded the mods of this run: it writes its record, whole, after the last one.
    pub fn are_loaded(&self) -> bool {
        self.root.join(LAST_LOAD).exists()
    }

    /// Each plugin's mod and how it went, once the game has been started.
    pub fn outcome(&self) -> Vec<(String, Result<(), String>)> {
        let text = fs::read(self.root.join(LAST_LOAD)).ok().map(|b| String::from_utf8_lossy(&b).into_owned());
        let loads = text.as_deref().map(read_loads);
        let of = |name: &str| match &loads {
            None => Err("The game ended before PengVIn had loaded its mods.".to_owned()),
            Some(loads) => loads.get(name).cloned().unwrap_or_else(|| Err("PengVIn left it out: its mod.toml is not valid, or a mod it requires is not switched on.".to_owned())),
        };
        self.placed.iter().map(|(id, name)| (id.clone(), name.as_ref().map_err(Clone::clone).and_then(|n| of(n)))).collect()
    }
}

/// By the name in the mods folder. A package with several libraries has a line for each: it failed when one of them did.
fn read_loads(text: &str) -> BTreeMap<&str, Result<(), String>> {
    let mut loads = BTreeMap::new();
    for line in text.lines() {
        let mut fields = line.splitn(4, '\t');
        let (Some(how), Some(_), Some(file)) = (fields.next(), fields.next(), fields.next()) else { continue };
        let result = if how == "loaded" { Ok(()) } else { Err(fields.next().unwrap_or("PengVIn gave no reason.").to_owned()) };
        let load = loads.entry(file.split('/').next().unwrap_or(file)).or_insert(Ok(()));
        if load.is_ok() {
            *load = result;
        }
    }
    loads
}

/// Copies a plugin in, unless the copy of an earlier run is still the same.
fn put(root: &Path, s: &Source) -> io::Result<()> {
    let (to, stamp_file) = (root.join(&s.name), root.join(STAMPS).join(&s.name));
    let mut files = Vec::new();
    walk(&s.from, Path::new(""), &mut files)?;
    files.sort();
    let stamp = files.iter().map(|(rel, len, time)| format!("{len} {time} {}\n", rel.display())).collect::<String>();
    if to.symlink_metadata().is_ok() && fs::read_to_string(&stamp_file).is_ok_and(|old| old == stamp) {
        return Ok(());
    }
    if to.symlink_metadata().is_ok() && !stamp_file.exists() {
        return Err(io::Error::other(format!("{} is in the way and was not put there by HorizonMods", to.display())));
    }
    // an empty stamp first: a copy that is cut off is ours, and is never taken for a whole one
    write(&stamp_file, "")?;
    remove(&to)?;
    for (rel, _, _) in &files {
        // joined to an empty path, a single file would get a slash at its end
        let (from, to) = if rel.as_os_str().is_empty() { (s.from.clone(), to.clone()) } else { (s.from.join(rel), to.join(rel)) };
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(from, to)?;
    }
    write(&stamp_file, &stamp)
}

/// The files below `root`, with size and time; links are left out. `root` may be a file.
fn walk(root: &Path, rel: &Path, out: &mut Vec<(PathBuf, u64, u128)>) -> io::Result<()> {
    let path = if rel.as_os_str().is_empty() { root.to_owned() } else { root.join(rel) };
    let meta = fs::symlink_metadata(&path)?;
    if meta.is_dir() {
        for entry in fs::read_dir(&path)? {
            walk(root, &rel.join(entry?.file_name()), out)?;
        }
    } else if meta.is_file() {
        let time = meta.modified()?.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        out.push((rel.to_owned(), meta.len(), time));
    }
    Ok(())
}

/// Removes a file, a link or a folder; one that is not there is fine.
fn remove(path: &Path) -> io::Result<()> {
    let done = match path.symlink_metadata() {
        Ok(m) if m.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(e) => Err(e),
    };
    done.or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
}

fn write(path: &Path, text: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    fs::write(&part, text)?;
    fs::rename(&part, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_with_one_library_that_failed_has_failed() {
        for text in ["failed\t1\tpack/a.so\tbad\nloaded\t2\tpack/b.so\n", "loaded\t1\tpack/a.so\nfailed\t2\tpack/b.so\tbad\n"] {
            assert_eq!(read_loads(text).get("pack"), Some(&Err("bad".to_owned())));
        }
    }

    struct Game(tempfile::TempDir);

    impl Game {
        fn new() -> Self {
            Self(tempfile::tempdir().unwrap())
        }
        fn game(&self) -> PathBuf {
            self.0.path().join("game")
        }
        fn mods(&self) -> PathBuf {
            self.0.path().join("mods")
        }
        /// Writes a file below `horizon/plugins` and names it as a plugin.
        fn plugin(&self, mod_id: &str, rel: &str, text: &str) -> Plugin {
            let file = self.game().join("horizon/plugins").join(rel);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, text).unwrap();
            Plugin { mod_id: mod_id.into(), file }
        }
        fn prepare(&self, plugins: &[Plugin]) -> Mods {
            Mods::prepare(self.mods(), &self.game(), plugins).unwrap()
        }
        fn read(&self, rel: &str) -> Option<String> {
            fs::read_to_string(self.mods().join(rel)).ok()
        }
    }

    #[test]
    fn packages_keep_their_folder_and_id_loose_ones_their_name_and_settings_stay() {
        let g = Game::new();
        g.plugin("", "ann/menu/mod.toml", "library = 'libmenu.so'");
        g.plugin("", "ann/menu/data/font.bin", "font");
        let package = g.plugin("ann/menu", "ann/menu/libmenu.so", "1");
        let loose = g.plugin("bob/speed", "speed.so", "2");
        g.prepare(&[package.clone(), loose]);
        assert_eq!((g.read("menu/libmenu.so").as_deref(), g.read("menu/data/font.bin").as_deref(), g.read("speed.so").as_deref()), (Some("1"), Some("font"), Some("2")));
        let state = g.read(".pengvin/state.toml").unwrap();
        assert!(state.starts_with("[enabled]\n") && state.contains("\"menu\" = true\n") && state.contains("\"speed\" = true\n"), "{state}");

        fs::create_dir_all(g.mods().join(".pengvin/config")).unwrap();
        fs::write(g.mods().join(".pengvin/config/speed.toml"), "x = 1").unwrap();
        fs::write(g.mods().join("theirs.so"), "not ours").unwrap();
        fs::remove_file(g.game().join("horizon/plugins/ann/menu/data/font.bin")).unwrap();
        g.prepare(&[package]);
        assert!(g.read("speed.so").is_none() && g.read("menu/data/font.bin").is_none(), "what is gone or off is taken out");
        assert!(g.read(".pengvin/config/speed.toml").is_some() && g.read("theirs.so").is_some());
        assert!(!g.read(".pengvin/state.toml").unwrap().contains("speed"));
    }

    #[test]
    fn an_unchanged_mod_is_not_copied_again_and_a_cut_off_copy_is() {
        let g = Game::new();
        let p = [g.plugin("bob/speed", "speed.so", "2")];
        g.prepare(&p);
        fs::write(g.mods().join("speed.so"), "the copy").unwrap();
        g.prepare(&p);
        assert_eq!(g.read("speed.so").as_deref(), Some("the copy"));
        fs::write(g.mods().join(".horizon/speed.so"), "").unwrap();
        g.prepare(&p);
        assert_eq!(g.read("speed.so").as_deref(), Some("2"));
    }

    #[test]
    fn each_plugin_gets_the_outcome_pengvin_recorded_or_a_reason() {
        let g = Game::new();
        let p = [
            g.plugin("a/good", "good.so", ""),
            g.plugin("a/bad", "bad.so", ""),
            g.plugin("a/left-out", "left.so", ""),
            g.plugin("a/windows", "x.asi", ""),
            g.plugin("b/twin", "b/good.so", ""),
        ];
        let mods = g.prepare(&p);
        fs::write(g.mods().join(LAST_LOAD), "loaded\t1\tgood.so\nfailed\t1\tbad.so\tno entry\n").unwrap();
        let out: BTreeMap<_, _> = mods.outcome().into_iter().collect();
        assert_eq!((&out["a/good"], &out["a/bad"]), (&Ok(()), &Err("no entry".to_owned())));
        let why = |id: &str| out[id].clone().unwrap_err();
        assert!(why("a/left-out").contains("left it out") && why("a/windows").contains("Windows") && why("b/twin").contains("also called good"));
        // the record of an earlier run says nothing about this one
        assert!(g.prepare(&p[..1]).outcome()[0].1.as_ref().unwrap_err().contains("ended before"));
    }

    #[test]
    fn a_file_somebody_else_put_there_is_never_replaced() {
        let g = Game::new();
        fs::create_dir_all(g.mods()).unwrap();
        fs::write(g.mods().join("speed.so"), "theirs").unwrap();
        let out = g.prepare(&[g.plugin("bob/speed", "speed.so", "2")]).outcome();
        assert!(out[0].1.as_ref().unwrap_err().contains("in the way"));
        assert_eq!(g.read("speed.so").as_deref(), Some("theirs"));
    }
}
