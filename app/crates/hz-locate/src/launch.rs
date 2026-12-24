use crate::spec::GameInstall;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Command;

/// The variables that lead into an AppImage mounted at `mount`, and what is left of each without it (None: nothing).
fn outside(mount: &str, vars: impl Iterator<Item = (OsString, OsString)>) -> Vec<(OsString, Option<String>)> {
    vars.filter_map(|(key, value)| {
        let value = value.to_str().filter(|v| v.contains(mount))?;
        // An empty part goes too: AppImage's start program leaves one at the end, and to the loader of libraries it means the
        // current folder, whatever lies in it.
        let left: Vec<&str> = value.split(':').filter(|p| !p.is_empty() && !p.starts_with(mount)).collect();
        Some((key, (!left.is_empty()).then(|| left.join(":"))))
    })
    .collect()
}

/// HorizonMods can run as an AppImage, whose start program points the paths of libraries, Python, GTK and more at the AppImage.
/// Programs that are not part of it (wine, git, the browser) must get the system's own, not a mix of both. Set anything the
/// program needs after this. Does nothing when HorizonMods is not an AppImage.
pub fn without_appimage(command: &mut Command) {
    let Some(mount) = std::env::var("APPDIR").ok().filter(|d| d.len() > 1) else { return };
    for (key, left) in outside(&mount, std::env::vars_os()) {
        match left {
            Some(v) => command.env(key, v),
            None => command.env_remove(key),
        };
    }
    command.env_remove("APPDIR").env_remove("APPIMAGE");
}

/// A launch described as data: the app never hardcodes any launcher or loader.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchPlan {
    pub exe: PathBuf,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub cwd: PathBuf,
}

impl LaunchPlan {
    pub fn direct(install: &GameInstall) -> Self {
        Self { exe: install.exe.clone(), args: Vec::new(), env: BTreeMap::new(), cwd: install.root.clone() }
    }

    /// Runs `wrapper` (a loader declared by a pack) with the game exe as its last argument.
    pub fn via_wrapper(install: &GameInstall, wrapper: PathBuf, wrapper_args: Vec<String>) -> Self {
        let mut args = wrapper_args;
        args.push(install.exe.display().to_string());
        Self { exe: wrapper, args, env: BTreeMap::new(), cwd: install.root.clone() }
    }

    /// Runs a program that starts the game by itself (a port with its own launcher): nothing about the game is passed, and it
    /// starts in its own folder, where such programs look for their files.
    pub fn standalone(program: PathBuf, args: Vec<String>) -> Self {
        let cwd = program.parent().map(PathBuf::from).unwrap_or_default();
        Self { exe: program, args, env: BTreeMap::new(), cwd }
    }

    pub fn with_args(mut self, args: impl IntoIterator<Item = String>) -> Self {
        self.args.extend(args);
        self
    }

    pub fn with_env(mut self, key: &str, value: &str) -> Self {
        self.env.insert(key.to_owned(), value.to_owned());
        self
    }

    pub fn to_command(&self) -> Command {
        let mut c = Command::new(&self.exe);
        without_appimage(&mut c);
        c.args(&self.args).envs(&self.env).current_dir(&self.cwd);
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::Store;

    fn install() -> GameInstall {
        GameInstall { store: Store::Steam, root: "/g".into(), exe: "/g/Game.exe".into() }
    }

    #[test]
    fn what_leads_into_the_appimage_is_left_out() {
        let vars = [("LD_LIBRARY_PATH", "/tmp/.mount_x/usr/lib/:/tmp/.mount_x/lib/:"), ("PATH", "/tmp/.mount_x/usr/bin/:/home/a/bin::/usr/bin"), ("PYTHONHOME", "/tmp/.mount_x/usr/"), ("HOME", "/home/a"), ("EMPTY", "")];
        let left = outside("/tmp/.mount_x", vars.iter().map(|(k, v)| (OsString::from(k), OsString::from(v))));
        let of = |k: &str| left.iter().find(|(key, _)| key == k).map(|(_, v)| v.as_deref());
        assert_eq!((of("LD_LIBRARY_PATH"), of("PYTHONHOME")), (Some(None), Some(None)), "an empty part would mean the current folder");
        assert_eq!(of("PATH"), Some(Some("/home/a/bin:/usr/bin")));
        assert_eq!((of("HOME"), of("EMPTY")), (None, None), "the rest stays as it is");
    }

    #[test]
    fn direct_and_wrapper() {
        let d = LaunchPlan::direct(&install()).with_args(["-windowed".to_owned()]).with_env("K", "V");
        assert_eq!((d.exe.as_path(), d.args.as_slice(), d.env["K"].as_str()), ("/g/Game.exe".as_ref(), ["-windowed".to_owned()].as_slice(), "V"));

        let w = LaunchPlan::via_wrapper(&install(), "/l/loader.exe".into(), vec!["--x".into()]);
        assert_eq!(w.args, ["--x".to_owned(), PathBuf::from("/g/Game.exe").display().to_string()]);
        let cmd = w.to_command();
        assert_eq!(cmd.get_program(), "/l/loader.exe");
        assert_eq!(cmd.get_current_dir(), Some(std::path::Path::new("/g")));
    }
}
