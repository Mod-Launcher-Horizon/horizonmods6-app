use crate::spec::GameInstall;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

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
