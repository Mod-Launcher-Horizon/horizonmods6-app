//! The ports a person has installed, which one is in use, and what they share. Saves are one folder for every port of the larp
//! family: each port's `data` folder is a link to it, so switching ports keeps the story. Shaders are never shared:
//! each port's cache lives in its own folder under `ports-data/<id>/cache`, linked into the port, and survives updates. Taking a
//! port off leaves the saves alone and asks only about the shaders.
use super::launcher::Launcher;
use super::{Backend, Res};
use crate::error::invalid;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const KEY: &str = "ports.installed";
/// Ports installed by HorizonMods record what they shipped here.
use super::port_install::{move_written, stamp, Stamps, SHIPPED};
/// Port id to the folder its own saves were set aside in, because the shared ones already held something.
const ASIDE: &str = "ports.saves_aside";
/// The launcher the person had set themselves, from before a port took its place.
const OWN_LAUNCHER: &str = "launcher.before_ports";
/// Ports built from the same engine, whose saves are the same: HorizonMods links their `data` folders to one place.
const SAVES_SHARED: &[&str] = &[];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledPort {
    pub id: String,
    pub name: String,
    pub url: String,
    pub exe: String,
    pub args: String,
    pub standalone: bool,
    /// What taking the port off deletes; empty for a folder the person owns.
    pub folder: String,
    /// The folder that holds the port's `data` and `cache`; empty when the port keeps its own and HorizonMods does not touch them.
    pub home: String,
    pub own_folder: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledView {
    pub id: String,
    pub name: String,
    pub active: bool,
    /// Its saves are the shared ones.
    pub shares_saves: bool,
    /// Size of the shader cache HorizonMods keeps for it; None when it keeps its own.
    pub cache_bytes: Option<u64>,
    pub folder: String,
    /// The program lives in a folder the person owns: taking the port off forgets it and deletes nothing there.
    pub keeps_files: bool,
    /// Where the saves this folder had before are set aside, while they are there.
    pub own_saves: Option<String>,
}

pub(crate) fn slug(s: &str) -> String {
    let t: String = s.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    t.trim_matches('-').chars().take(60).collect()
}

/// Whether the port at this address shares the larp-family saves.
pub(crate) fn shares_saves(url: &str) -> bool {
    let u = url.to_lowercase();
    SAVES_SHARED.iter().any(|s| u.contains(s))
}

fn is_link(p: &Path) -> bool {
    std::fs::read_link(p).is_ok()
}

/// Removes the link itself, never what it points to: a junction goes with remove_dir, a Unix symlink with remove_file.
fn remove_link(p: &Path) -> std::io::Result<()> {
    std::fs::remove_dir(p).or_else(|_| std::fs::remove_file(p))
}

/// A directory link: a junction on Windows (no administrator rights needed), a symlink elsewhere.
fn make_link(link: &Path, target: &Path) -> Res<()> {
    // made directly, not with `cmd /C mklink`: cmd would read `&`, `|` or `%NAME%` in a folder name as part of a command
    #[cfg(windows)]
    let ok = hz_apply::make_junction(link, target).is_ok();
    #[cfg(not(windows))]
    let ok = std::os::unix::fs::symlink(target, link).is_ok();
    if ok && is_link(link) { Ok(()) } else { Err(invalid(format!("Could not link {} to {}.", link.display(), target.display()))) }
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let (src, dst) = (e.path(), to.join(e.file_name()));
        let kind = e.file_type()?;
        if kind.is_symlink() {
            continue;
        } else if kind.is_dir() {
            copy_tree(&src, &dst)?;
        } else {
            std::fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

fn dir_bytes(p: &Path) -> u64 {
    std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| match e.file_type() {
        Ok(t) if t.is_dir() => dir_bytes(&e.path()),
        Ok(t) if t.is_file() => e.metadata().map_or(0, |m| m.len()),
        _ => 0,
    }).sum()
}

/// Removes every directory link inside `root` (two levels deep) without touching what it points to, so deleting the folder
/// afterwards can never reach the shared saves or the shader cache.
pub(crate) fn strip_links(root: &Path) {
    for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let p = e.path();
        if is_link(&p) {
            let _ = remove_link(&p);
        } else if p.is_dir() {
            for f in std::fs::read_dir(&p).into_iter().flatten().flatten() {
                if is_link(&f.path()) {
                    let _ = remove_link(&f.path());
                }
            }
        }
    }
}

impl Backend {
    pub(crate) fn port_list(&self) -> Vec<InstalledPort> {
        self.kv_json(KEY).unwrap_or_default()
    }

    fn shared_saves(&self) -> PathBuf {
        self.dirs.root.join("gamedata").join("saves")
    }

    fn port_cache(&self, id: &str) -> PathBuf {
        self.dirs.root.join("ports-data").join(id).join("cache")
    }

    /// Makes `link` point at `target`. A real folder already there is moved in when `target` is empty, and otherwise set aside
    /// next to it (never deleted), so nothing a person had is lost; the answer is where, when what is in `target` now differs
    /// from what the person had.
    fn point_at(&self, link: &Path, target: &Path) -> Res<Option<PathBuf>> {
        let mut set_aside = None;
        std::fs::create_dir_all(target)?;
        if is_link(link) {
            if std::fs::canonicalize(link).ok() == std::fs::canonicalize(target).ok() {
                return Ok(None);
            }
            remove_link(link)?;
        } else if link.is_dir() {
            let empty = std::fs::read_dir(target)?.next().is_none();
            if empty {
                std::fs::remove_dir(target)?;
                if std::fs::rename(link, target).is_err() {
                    std::fs::create_dir_all(target)?;
                    copy_tree(link, target)?;
                    let aside = link.with_file_name(format!("{}.hz-before-{}", link.file_name().unwrap_or_default().to_string_lossy(), self.now()));
                    std::fs::rename(link, aside)?;
                }
            } else {
                let aside = link.with_file_name(format!("{}.hz-before-{}", link.file_name().unwrap_or_default().to_string_lossy(), self.now()));
                std::fs::rename(link, &aside)?;
                if dir_bytes(&aside) > 0 {
                    set_aside = Some(aside);
                }
            }
        } else if link.exists() {
            return Err(invalid(format!("{} is in the way.", link.display())));
        }
        make_link(link, target)?;
        Ok(set_aside)
    }

    fn asides(&self) -> std::collections::BTreeMap<String, String> {
        self.kv_json(ASIDE).unwrap_or_default()
    }

    /// Puts a port in the launcher setting. What the person had set there themselves is remembered, to come back when the port goes.
    fn port_takes_launcher(&self, p: &InstalledPort) -> Res<Launcher> {
        let now = self.launcher_get();
        let l = self.launcher_set(&p.exe, &p.args, p.standalone)?;
        if !self.port_list().iter().chain([p]).any(|x| x.exe == now.exe && x.args == now.args) {
            self.set_kv_json(OWN_LAUNCHER, &now)?;
        }
        Ok(l)
    }

    /// Points a port's `data` at the shared saves and its `cache` at its own cache folder.
    fn link_port(&self, p: &InstalledPort) -> Res<()> {
        if p.home.is_empty() {
            return Ok(());
        }
        let home = Path::new(&p.home);
        let saves = self.shared_saves();
        if let Some(aside) = self.point_at(&home.join("data"), &saves)? {
            let aside = aside.display().to_string();
            self.notice("saves", &format!("{} now uses the saves your ports share, which already held a game. The saves this folder had are untouched, in {aside}. {}", p.name, if p.own_folder { "You can put them back when you remove the port." } else { "Copy them from there if they are the ones you want." }));
            let mut all = self.asides();
            all.insert(p.id.clone(), aside);
            self.set_kv_json(ASIDE, &all)?;
        }
        if !p.own_folder {
            self.point_at(&home.join("cache"), &self.port_cache(&p.id))?;
        }
        self.saves_adopt(&saves);
        Ok(())
    }

    /// Records an installed port (replacing an older record of the same id), links its data, and makes it the one in use.
    pub(crate) fn register_port(&self, mut p: InstalledPort) -> Res<()> {
        p.id = slug(&p.id);
        if p.id.is_empty() {
            return Err(invalid("The port has no name."));
        }
        if let Err(e) = self.link_port(&p) {
            // the port is installed and works; only the shared saves failed, which the person should know about
            self.notice("ports", &format!("{} is installed, but its saves could not be shared with the other ports: {}", p.name, crate::error::user_message(&e)));
            p.home.clear();
        }
        let mut list = self.port_list();
        list.retain(|x| x.id != p.id);
        list.push(p.clone());
        self.port_takes_launcher(&p)?; // before the list is saved: it tells a port in use from the person's own launcher
        self.set_kv_json(KEY, &list)?;
        Ok(())
    }

    /// The short name (lower case) of the game port in use, when the launcher is one of the installed ports. A core says itself
    /// which one it counts as, and every other fork of the CNF port counts as `larp`: what is made for one runs on the others.
    pub(crate) fn active_port(&self) -> Option<String> {
        if let Some(core) = super::core_api::of(&self.launcher_get()) {
            return Some(core.family);
        }
        self.ports_installed().into_iter().find(|p| p.active).map(|p| slug(&p.name)).or_else(|| super::cnf::is_cnf(&self.launcher_get()).then(|| "larp".to_owned()))
    }

    pub fn ports_installed(&self) -> Vec<InstalledView> {
        let now = self.launcher_get();
        let asides = self.asides();
        self.port_list()
            .into_iter()
            .map(|p| {
                let own_cache = !p.home.is_empty() && !p.own_folder;
                InstalledView {
                    active: !now.exe.is_empty() && now.exe == p.exe && now.args == p.args,
                    shares_saves: !p.home.is_empty(),
                    cache_bytes: own_cache.then(|| dir_bytes(&self.port_cache(&p.id))),
                    folder: p.folder.clone(),
                    keeps_files: p.own_folder,
                    own_saves: asides.get(&p.id).filter(|a| Path::new(a).is_dir()).cloned(),
                    id: p.id,
                    name: p.name,
                }
            })
            .collect()
    }

    /// Switches to another installed port. Its `data` is linked to the shared saves first, so the story carries over.
    pub fn ports_activate(&self, id: &str) -> Res<Launcher> {
        let _one = self.one_port_at_a_time()?;
        self.require_game_stopped_for("switching ports")?;
        let p = self.port_list().into_iter().find(|p| p.id == id).ok_or_else(|| invalid("That port is not installed."))?;
        if !Path::new(&p.exe).is_file() {
            return Err(invalid(format!("{} is no longer where it was installed. Install it again.", p.name)));
        }
        // a port that a script starts has the shell as its program, and that is always there
        if let Some(script) = (Launcher { exe: p.exe.clone(), args: p.args.clone(), standalone: p.standalone }).missing_script() {
            return Err(invalid(format!("{} is no longer where it was added: {} was not found. If its folder is on another drive, connect it. Otherwise add it again, or take it off.", p.name, script.display())));
        }
        self.link_port(&p)?;
        self.port_takes_launcher(&p)
    }

    pub(super) fn require_game_stopped_for(&self, what: &str) -> Res<()> {
        if self.is_game_running() { Err(invalid(format!("Close the game before {what}."))) } else { Ok(()) }
    }

    /// Takes a port off. The saves always stay. `remove_shaders` also deletes the shader cache kept for it; without it the cache
    /// waits and is used again if the port is installed again.
    pub fn ports_uninstall(&self, id: &str, remove_shaders: bool) -> Res<Vec<InstalledView>> {
        self.ports_uninstall_with(id, remove_shaders, false)
    }

    /// `own_saves`: a folder the person owns gets back the saves it had before the port was added, with a copy of the shared
    /// ones beside them; otherwise it is the other way round.
    pub fn ports_uninstall_with(&self, id: &str, remove_shaders: bool, own_saves: bool) -> Res<Vec<InstalledView>> {
        let _one = self.one_port_at_a_time()?;
        self.require_game_stopped_for("taking a port off")?;
        let mut list = self.port_list();
        let p = list.iter().find(|p| p.id == id).cloned().ok_or_else(|| invalid("That port is not installed."))?;
        if !p.home.is_empty() {
            let home = Path::new(&p.home);
            let data = home.join("data");
            let mut asides = self.asides();
            let aside = asides.remove(&p.id).map(PathBuf::from).filter(|a| a.is_dir());
            if is_link(&data) {
                remove_link(&data)?;
                if p.own_folder {
                    // a folder the person owns gets its own copy of the saves back
                    if let Some(theirs) = aside.as_ref().filter(|_| own_saves) {
                        copy_tree(&self.shared_saves(), &home.join(format!("data.hz-shared-{}", self.now())))?;
                        std::fs::rename(theirs, &data)?;
                    } else {
                        copy_tree(&self.shared_saves(), &data)?;
                    }
                }
            }
            if let Some(theirs) = aside.as_ref().filter(|a| !p.own_folder && a.is_dir()) {
                // the port's folder is deleted below, and no save ever goes with it
                let kept = self.dirs.root.join("gamedata").join(format!("saves-{}-{}", p.id, self.now()));
                std::fs::create_dir_all(self.dirs.root.join("gamedata"))?;
                std::fs::rename(theirs, &kept)?;
                self.notice("saves", &format!("The saves {} had before it used the shared ones are in {}.", p.name, kept.display()));
            }
            self.set_kv_json(ASIDE, &asides)?;
            let cache = home.join("cache");
            if !p.own_folder && is_link(&cache) {
                remove_link(&cache)?;
            }
        }
        let ports_root = self.dirs.root.join("ports");
        let folder = PathBuf::from(&p.folder);
        if !p.own_folder && !p.folder.is_empty() && folder.starts_with(&ports_root) && folder != ports_root {
            strip_links(&folder);
            // saves and settings the port wrote are not the person's to lose: they move out before the folder goes
            let shipped: Stamps = std::fs::read(folder.join(SHIPPED)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            if folder.is_dir() {
                let kept = self.dirs.root.join("gamedata").join(format!("saves-{}-{}", p.id, self.now()));
                let written = |rel: &Path, _: &Path| rel != Path::new(SHIPPED) && shipped.get(rel.to_string_lossy().as_ref()) != stamp(&folder.join(rel)).as_ref();
                let moved = move_written(&folder, &kept, Path::new(""), &written).map_err(|_| invalid("The port is in use. Close it and try again."))?;
                if moved > 0 {
                    self.notice("saves", &format!("What {} had written (saves, settings) is in {}.", p.name, kept.display()));
                }
            }
            std::fs::remove_dir_all(&folder).map_err(|_| invalid("The port is in use. Close it and try again."))?;
        }
        if remove_shaders && !p.own_folder {
            let _ = std::fs::remove_dir_all(self.dirs.root.join("ports-data").join(&p.id));
        }
        let now = self.launcher_get();
        if now.exe == p.exe && now.args == p.args {
            let own: Launcher = self.kv_json(OWN_LAUNCHER).unwrap_or_default();
            if own.exe.is_empty() || self.launcher_set(&own.exe, &own.args, own.standalone).is_err() {
                self.launcher_set("", "", false)?;
            } else {
                self.notice("ports", &format!("{} is your launcher again, as before you added {}.", own.exe, p.name));
            }
        }
        list.retain(|x| x.id != p.id);
        self.set_kv_json(KEY, &list)?;
        // a port that is gone is not followed any more: its repository's news is not about anything on this PC
        if !p.url.is_empty() {
            let _ = self.ports_unfollow(&p.url);
        }
        Ok(self.ports_installed())
    }
}
