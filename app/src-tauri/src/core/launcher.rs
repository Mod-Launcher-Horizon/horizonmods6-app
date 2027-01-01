//! A launcher chosen by the person: a program that starts the game for them (for example a console compatibility
//! runtime). It is used for every launch, stock included. Normally it gets the game executable as its last argument; a
//! `standalone` one (a port with its own launcher that finds the game itself) gets nothing about the game.
use super::{Backend, Res};
use crate::error::invalid;
use serde::{Deserialize, Serialize};

const KEY: &str = "launcher";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Launcher {
    pub exe: String,
    pub args: String,
    /// The program starts the game itself, so the game's file is not added to its arguments.
    #[serde(default)]
    pub standalone: bool,
}

/// Splits on spaces; text inside double quotes stays together.
pub(crate) fn split_args(text: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted, mut any) = (Vec::new(), String::new(), false, false);
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            c => {
                cur.push(c);
                any = true;
            }
        }
    }
    if any {
        out.push(cur);
    }
    out
}

impl Launcher {
    /// The file that decides what runs: the script a shell launcher is given, otherwise the launcher itself.
    pub(crate) fn started(&self) -> Option<std::path::PathBuf> {
        let exe = std::path::Path::new(&self.exe);
        exe.file_name()?;
        Some(self.script().filter(|s| s.parent().is_some_and(std::path::Path::is_dir)).unwrap_or_else(|| exe.to_path_buf()))
    }

    /// The script of a shell launcher, when it is not where the launcher says.
    pub(super) fn missing_script(&self) -> Option<std::path::PathBuf> {
        self.script().filter(|s| s.is_absolute() && !s.is_file())
    }

    /// The script a shell launcher is given.
    fn script(&self) -> Option<std::path::PathBuf> {
        let name = std::path::Path::new(&self.exe).file_name()?.to_string_lossy().to_ascii_lowercase();
        let is_script = |a: &String| [".ps1", ".cmd", ".bat"].iter().any(|e| a.to_ascii_lowercase().ends_with(e));
        ["powershell.exe", "pwsh.exe", "cmd.exe"].contains(&name.as_str()).then(|| split_args(&self.args).into_iter().find(is_script)).flatten().map(Into::into)
    }
}

impl Backend {
    pub fn launcher_get(&self) -> Launcher {
        let raw: Option<serde_json::Value> = self.kv_json(KEY);
        let mut l: Launcher = raw.as_ref().and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
        // a launcher saved before the option existed that sits in a port HorizonMods installed is one of those
        if raw.as_ref().is_some_and(|v| v.get("standalone").is_none()) && std::path::Path::new(&l.exe).starts_with(self.dirs.root.join("ports")) {
            l.standalone = true;
        }
        l
    }

    /// An empty `exe` removes the launcher.
    pub fn launcher_set(&self, exe: &str, args: &str, standalone: bool) -> Res<Launcher> {
        let exe = exe.trim();
        let l = if exe.is_empty() {
            Launcher::default()
        } else {
            let path = std::path::Path::new(exe);
            let is_exe = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"));
            if !path.is_absolute() || !path.is_file() || (cfg!(windows) && !is_exe) {
                return Err(invalid(if cfg!(windows) { "Choose the launcher's .exe file." } else { "Choose the launcher's program file." }));
            }
            #[cfg(unix)]
            if !is_exe && std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(path)?.permissions()) & 0o111 == 0 {
                return Err(invalid("That file is not allowed to run as a program. Allow it in the file's properties (or with chmod +x), then choose it again."));
            }
            let parts = split_args(args);
            if parts.len() > 16 || parts.iter().any(|a| a.chars().count() > 200) {
                return Err(invalid("At most 16 arguments of up to 200 characters."));
            }
            Launcher { exe: exe.to_owned(), args: args.trim().to_owned(), standalone }
        };
        if l != self.launcher_get() {
            // the plugin loader proxy beside the old launcher is not needed there any more
            self.runner_proxy_remove();
        }
        self.set_kv_json(KEY, &l)?;
        Ok(l)
    }

    /// The program and arguments to start the game through, if one is set. One that is gone is an error, before anything is changed.
    pub(crate) fn chosen_launcher(&self) -> Res<Option<(std::path::PathBuf, Vec<String>, bool)>> {
        let l = self.launcher_get();
        if l.exe.is_empty() {
            return Ok(None);
        }
        let exe = std::path::PathBuf::from(&l.exe);
        if !exe.is_file() {
            return Err(invalid(format!("The launcher {} was not found. Choose it again in Settings, or remove it.", l.exe)));
        }
        // the shell itself is always there; without its script it would only close again, after the mods were put in
        if let Some(script) = l.missing_script() {
            return Err(invalid(format!("{}, which starts the game, was not found. If its folder is on another drive, connect it. If it was moved, add the port again in Settings, or remove the launcher there.", script.display())));
        }
        Ok(Some((exe, split_args(&l.args), l.standalone)))
    }
}

#[cfg(test)]
mod tests {
    use super::split_args;

    #[test]
    fn arguments_split_on_spaces_and_keep_quoted_text() {
        assert_eq!(split_args("launch --res 1440"), ["launch", "--res", "1440"]);
        assert_eq!(split_args("  play \"C:\\My Games\\x\"  "), ["play", "C:\\My Games\\x"]);
        assert_eq!(split_args("\"\" a"), ["", "a"]);
        assert!(split_args("   ").is_empty());
    }
}
