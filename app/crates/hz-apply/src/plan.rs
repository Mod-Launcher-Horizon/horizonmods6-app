use crate::stage::PlaceRule;
use crate::{ApplyError, IoContext, Result, SafePath};
use hz_kernel::graph::{SeqItem, sequence};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

/// An enabled mod as the planner sees it (see `StagedPack::to_plan_mod`).
#[derive(Debug, Clone)]
pub struct PlanMod {
    pub ident: String,
    pub rev: String,
    pub staged: PathBuf,
    pub place: Vec<PlaceRule>,
    /// Idents that must come earlier in the Sequence.
    pub needs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedFile {
    pub dest: SafePath,
    pub src: PathBuf,
    pub ident: String,
}

/// Several mods write `dest`; the last one in the Sequence wins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub dest: SafePath,
    pub winner: String,
    pub losers: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// Final Sequence (idents, first applied first).
    pub order: Vec<String>,
    pub mods: Vec<(String, String)>,
    pub files: Vec<PlannedFile>,
    pub conflicts: Vec<Conflict>,
}

fn list_files(dir: &Path, rel: &mut Vec<String>, prefix: &str) -> Result<()> {
    let mut entries: Vec<_> = fs::read_dir(dir).ctx(|| format!("list {}", dir.display()))?.collect::<std::io::Result<_>>().ctx(|| format!("list {}", dir.display()))?;
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let name = e.file_name().to_string_lossy().into_owned();
        let ty = e.file_type().ctx(|| format!("stat {}", e.path().display()))?;
        let rel_name = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        SafePath::parse(&rel_name)?;
        if ty.is_dir() {
            list_files(&e.path(), rel, &rel_name)?;
        } else if ty.is_file() {
            rel.push(rel_name);
        } else {
            return Err(ApplyError::UnsafeContent(format!("{rel_name} is a link, which a pack may not contain")));
        }
    }
    Ok(())
}

fn expand(m: &PlanMod, rule: &PlaceRule, dest: &SafePath) -> Result<Vec<(SafePath, PathBuf)>> {
    let src = rule.src.join_to(&m.staged);
    let meta = fs::symlink_metadata(&src).ctx(|| format!("stat {}", src.display()))?;
    if meta.is_dir() {
        let mut files = Vec::new();
        list_files(&src, &mut files, "")?;
        files.iter().map(|f| Ok((dest.join(&SafePath::parse(f)?), src.join(f)))).collect()
    } else if meta.is_file() {
        let target = if rule.dest_dir { dest.join(&SafePath::parse(rule.src.file_name())?) } else { dest.clone() };
        Ok(vec![(target, src)])
    } else {
        Err(ApplyError::UnsafeContent(format!("{} is a link, which a pack may not contain", rule.src.as_str())))
    }
}

/// Turns the enabled mods into one file list. `mods` is in the user's order; hard needs may move a
/// mod later. Later mods overwrite earlier ones and every overwrite is reported as a conflict.
pub fn plan(mods: &[PlanMod]) -> Result<Plan> {
    let mut seen = std::collections::HashSet::new();
    if let Some(m) = mods.iter().find(|m| !seen.insert(m.ident.as_str())) {
        return Err(ApplyError::Invalid(format!("{} listed twice", m.ident)));
    }
    let items: Vec<SeqItem> = mods.iter().map(|m| SeqItem { ident: m.ident.clone(), after: m.needs.clone() }).collect();
    let order = sequence(&items).map_err(|e| ApplyError::Dependency(e.to_string()))?;
    let by_ident: HashMap<&str, &PlanMod> = mods.iter().map(|m| (m.ident.as_str(), m)).collect();

    let mut files: HashMap<String, PlannedFile> = HashMap::new();
    let mut conflicts: HashMap<String, Conflict> = HashMap::new();
    let mut folders = HashMap::new();
    for ident in &order {
        let m = by_ident[ident.as_str()];
        for rule in &m.place {
            let Some(dest) = &rule.dest else { continue };
            for (d, src) in expand(m, rule, dest)? {
                let key = d.fold_case();
                let d = one_spelling(&d, &mut folders)?;
                let new = PlannedFile { dest: d.clone(), src, ident: m.ident.clone() };
                if let Some(prev) = files.insert(key.clone(), new)
                    && prev.ident != m.ident
                {
                    let c = conflicts.entry(key).or_insert_with(|| Conflict { dest: d, winner: m.ident.clone(), losers: vec![] });
                    c.winner = m.ident.clone();
                    if !c.losers.contains(&prev.ident) {
                        c.losers.push(prev.ident);
                    }
                }
            }
        }
    }
    file_and_folder(&files)?;
    let mut files: Vec<_> = files.into_values().collect();
    files.sort_by_key(|f| f.dest.fold_case());
    let mut conflicts: Vec<_> = conflicts.into_values().collect();
    conflicts.sort_by_key(|c| c.dest.fold_case());
    let mods = order.iter().map(|i| (i.clone(), by_ident[i.as_str()].rev.clone())).collect();
    Ok(Plan { order, mods, files, conflicts })
}

/// A file of one rule where another needs a folder (`x` and `x/y`) can never be placed. Said here, before anything is changed,
/// and by name: what the disk says later names no mod.
fn file_and_folder(files: &HashMap<String, PlannedFile>) -> Result<()> {
    let mut clash: Option<(&PlannedFile, &PlannedFile)> = None;
    for (key, inner) in files {
        let file = key.match_indices('/').find_map(|(i, _)| files.get(&key[..i]));
        // the first by name, so that it is the same one every time
        if let Some(file) = file
            && clash.is_none_or(|(_, c)| inner.dest < c.dest)
        {
            clash = Some((file, inner));
        }
    }
    let Some((file, inner)) = clash else { return Ok(()) };
    let (path, a, b) = (file.dest.as_str(), &file.ident, &inner.ident);
    Err(ApplyError::Invalid(if a == b {
        format!("{a} can't be used: it installs {path} both as a file and as a folder. Switch it off in the Garage, and tell its creator.")
    } else {
        format!("{a} and {b} can't be used together: {path} is a file of {a} and a folder of {b}. Switch one of them off in the Garage.")
    }))
}

/// `Textures/a` and `textures/b` are in one folder for the game, and for Windows; on Linux they would be two. The spelling met
/// first is used for all.
fn one_spelling(dest: &SafePath, folders: &mut HashMap<String, String>) -> Result<SafePath> {
    let mut path = String::new();
    let last = dest.as_str().matches('/').count();
    for (i, part) in dest.as_str().split('/').enumerate() {
        let joined = if i == 0 { part.to_owned() } else { format!("{path}/{part}") };
        // the last part is the file, whose own spelling stays
        path = if i == last { joined } else { folders.entry(joined.to_lowercase()).or_insert(joined).clone() };
    }
    SafePath::parse(&path)
}

/// The plan for the game in `root`: where a folder or file is there already under another case, its name on disk is used. Windows
/// does that by itself; on Linux a mod's `data/Car.cfg` would otherwise lie beside the game's `Data/car.cfg` and do nothing.
pub fn plan_in(root: &Path, mods: &[PlanMod]) -> Result<Plan> {
    let mut plan = plan(mods)?;
    if cfg!(not(windows)) {
        let mut listed = HashMap::new();
        for dest in plan.files.iter_mut().map(|f| &mut f.dest).chain(plan.conflicts.iter_mut().map(|c| &mut c.dest)) {
            *dest = on_disk(root, dest, &mut listed)?;
        }
    }
    Ok(plan)
}

fn on_disk(root: &Path, dest: &SafePath, listed: &mut HashMap<PathBuf, Vec<String>>) -> Result<SafePath> {
    let mut dir = root.to_path_buf();
    let mut out = Vec::new();
    for part in dest.as_str().split('/') {
        let names = listed.entry(dir.clone()).or_insert_with(|| {
            let mut names: Vec<_> = fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            names.sort();
            names
        });
        let folded = part.to_lowercase();
        let name = if names.iter().any(|n| n == part) { part } else { names.iter().find(|n| n.to_lowercase() == folded).map_or(part, String::as_str) };
        dir.push(name);
        out.push(name.to_owned());
    }
    SafePath::parse(&out.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::StagedPack;
    use hz_bench::PackFolder;

    fn staged(dir: &Path, p: PackFolder) -> PlanMod {
        let d = dir.join(format!("p{}", fs::read_dir(dir).unwrap().count()));
        p.write_dir(&d);
        StagedPack::open(&d).unwrap().to_plan_mod()
    }

    #[test]
    fn one_folder_has_one_spelling_and_the_one_on_disk_wins() {
        let t = tempfile::tempdir().unwrap();
        let staging = t.path().join("staged");
        fs::create_dir_all(&staging).unwrap();
        let a = staged(&staging, PackFolder::new("ann/one", "1.0.0").file("a", b"1").place("a", Some("game:/horizon/Textures/a.dds")));
        let b = staged(&staging, PackFolder::new("bob/two", "1.0.0").file("b", b"2").place("b", Some("game:/horizon/textures/b.dds")));
        let dests = |p: Plan| p.files.iter().map(|f| f.dest.as_str().to_owned()).collect::<Vec<_>>();
        assert_eq!(dests(plan(&[a.clone(), b.clone()]).unwrap()), ["horizon/Textures/a.dds", "horizon/Textures/b.dds"]);
        let game = t.path().join("game");
        fs::create_dir_all(game.join("Horizon/TEXTURES")).unwrap();
        fs::write(game.join("Horizon/TEXTURES/B.dds"), b"original").unwrap();
        if cfg!(not(windows)) {
            assert_eq!(dests(plan_in(&game, &[a, b]).unwrap()), ["Horizon/TEXTURES/a.dds", "Horizon/TEXTURES/B.dds"]);
        }
    }

    #[test]
    fn expands_files_and_dirs() {
        let t = tempfile::tempdir().unwrap();
        let m = staged(
            t.path(),
            PackFolder::new("ann/one", "1.0.0")
                .file("bin/x.dll", b"1")
                .file("bin/sub/y.dll", b"2")
                .file("cfg.ini", b"3")
                .file("notes.txt", b"4")
                .place("bin/", Some("game:/horizon/plugins/"))
                .place("cfg.ini", Some("game:/horizon/cfg/one.ini"))
                .place("notes.txt", None),
        );
        let p = plan(&[m]).unwrap();
        let dests: Vec<_> = p.files.iter().map(|f| f.dest.as_str()).collect();
        assert_eq!(dests, ["horizon/cfg/one.ini", "horizon/plugins/sub/y.dll", "horizon/plugins/x.dll"]);
        assert!(p.conflicts.is_empty());
    }

    #[test]
    fn later_mod_wins_and_conflicts_are_reported() {
        let t = tempfile::tempdir().unwrap();
        let mk = |id: &str, body: &[u8]| staged(t.path(), PackFolder::new(id, "1.0.0").file("f", body).place("f", Some("game:/horizon/same.cfg")));
        let p = plan(&[mk("ann/one", b"1"), mk("ann/two", b"2"), mk("ann/three", b"3")]).unwrap();
        assert_eq!(p.files.len(), 1);
        assert_eq!(p.files[0].ident, "ann/three");
        assert_eq!(fs::read(&p.files[0].src).unwrap(), b"3");
        assert_eq!(p.conflicts, vec![Conflict { dest: SafePath::parse("horizon/same.cfg").unwrap(), winner: "ann/three".into(), losers: vec!["ann/one".into(), "ann/two".into()] }]);
    }

    #[test]
    fn case_variants_collide() {
        let t = tempfile::tempdir().unwrap();
        let a = staged(t.path(), PackFolder::new("ann/one", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/Same.CFG")));
        let b = staged(t.path(), PackFolder::new("ann/two", "1.0.0").file("f", b"2").place("f", Some("game:/horizon/same.cfg")));
        let p = plan(&[a, b]).unwrap();
        assert_eq!((p.files.len(), p.conflicts.len()), (1, 1));
    }

    #[test]
    fn a_file_where_another_rule_needs_a_folder_is_said_with_the_mods_it_comes_from() {
        let t = tempfile::tempdir().unwrap();
        let mk = |id: &str, dests: &[&str]| staged(t.path(), dests.iter().enumerate().fold(PackFolder::new(id, "1.0.0"), |p, (i, d)| p.file(&format!("f{i}"), b"1").place(&format!("f{i}"), Some(&format!("game:/horizon/{d}")))));
        let said = |mods: &[PlanMod]| plan(mods).unwrap_err().to_string();

        let both = said(&[mk("ann/fine", &["a", "ab/c"]), mk("ann/both", &["x/deep/y", "X"])]);
        assert!(both.contains("ann/both can't be used") && !both.contains("ann/fine"), "{both}");
        for mods in [[mk("ann/file", &["x"]), mk("bob/folder", &["x/deep/y"])], [mk("bob/folder", &["x/deep/y"]), mk("ann/file", &["x"])]] {
            let two = said(&mods);
            assert!(two.contains("ann/file and bob/folder can't be used together: horizon/x is a file of ann/file"), "{two}");
        }
        assert!(plan(&[mk("ann/one", &["x/y"]), mk("ann/two", &["x/z", "xy"])]).is_ok());
    }

    #[test]
    fn needs_reorder_and_cycles_fail() {
        let t = tempfile::tempdir().unwrap();
        let app = staged(t.path(), PackFolder::new("ann/app", "1.0.0").needs("ann/lib", "*").file("f", b"app").place("f", Some("game:/horizon/x")));
        let lib = staged(t.path(), PackFolder::new("ann/lib", "1.0.0").file("f", b"lib").place("f", Some("game:/horizon/x")));
        let p = plan(&[app.clone(), lib.clone()]).unwrap();
        assert_eq!(p.order, ["ann/lib", "ann/app"]);
        assert_eq!(p.files[0].ident, "ann/app", "dependent loads later and wins");

        let mut cyc = lib;
        cyc.needs = vec!["ann/app".into()];
        assert!(matches!(plan(&[app, cyc]), Err(ApplyError::Dependency(_))));
    }

    #[test]
    fn duplicate_idents_are_rejected() {
        let t = tempfile::tempdir().unwrap();
        let a = staged(t.path(), PackFolder::new("ann/one", "1.0.0"));
        assert!(plan(&[a.clone(), a]).is_err());
    }
}
