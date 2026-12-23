//! PengVIn, a Linux-only port that lives on Radicle and is built from source by its own signed `install.sh` (the author's script
//! checks the release signature, builds and installs under `~/.local/share/PengVIn`). Only this one repository id is accepted:
//! HorizonMods never runs an install script for any other address. The script is told there is no screen, so it does not open
//! PengVIn by itself, and the person confirms first.
use super::port_install::{PortInstalled, PortPlan};
use super::{Backend, Res};
use crate::error::invalid;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const RID: &str = "z2K8fticzSEZb5PF9YDFk2GHY3V3b";
/// A build from source takes a while on a slow PC; past this the script is stopped.
const BUDGET: Duration = Duration::from_secs(90 * 60);

/// Whether this address is the PengVIn repository on Radicle (`rad:` id or a radicle.network page).
pub(crate) fn is_pengvin(url: &str) -> bool {
    let u = url.trim();
    (u.starts_with("rad:") || u.to_lowercase().starts_with("https://radicle.network/")) && u.contains(RID)
}

fn tool_path(home: &Path, path_var: &str) -> String {
    format!("{}:{}:{path_var}", home.join(".radicle/bin").display(), home.join(".cargo/bin").display())
}

fn find_tool(name: &str, path: &str) -> Option<PathBuf> {
    path.split(':').map(|d| Path::new(d).join(name)).find(|p| p.is_file())
}

/// What the person has to install first, in plain words; empty when all is there.
pub(crate) fn missing_tools(path: &str) -> Vec<&'static str> {
    let need: [(&[&str], &str); 6] = [
        (&["rad"], "Radicle (radicle.xyz; then run rad auth and rad node start)"),
        (&["git"], "git"),
        (&["rustup"], "Rustup (rustup.rs)"),
        (&["cargo"], "Cargo (comes with Rustup)"),
        (&["cc", "gcc"], "a C compiler (gcc)"),
        (&["glslangValidator"], "glslang (glslangValidator)"),
    ];
    need.iter().filter(|(names, _)| names.iter().all(|n| find_tool(n, path).is_none())).map(|(_, what)| *what).collect()
}

impl Backend {
    pub(crate) fn pengvin_plan(&self) -> Res<PortPlan> {
        if !cfg!(target_os = "linux") {
            return Err(invalid("PengVIn runs on Linux only."));
        }
        Ok(PortPlan { asset: "PengVIn (built from its signed source)".into(), size: 0, tag: "signed release".into(), verified: true, source: true })
    }

    /// Clones the repository with Radicle, runs the author's installer, then makes the installed program the launcher.
    pub(crate) fn pengvin_install(&self) -> Res<PortInstalled> {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
        let data_home = match std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()) {
            Some(d) => d,
            None => home.join(".local/share"),
        };
        self.pengvin_install_with(&home, &data_home, &std::env::var("PATH").unwrap_or_default())
    }

    pub(crate) fn pengvin_install_with(&self, home: &Path, data_home: &Path, path_var: &str) -> Res<PortInstalled> {
        if !cfg!(target_os = "linux") {
            return Err(invalid("PengVIn runs on Linux only."));
        }
        let path = tool_path(home, path_var);
        let missing = missing_tools(&path);
        if !missing.is_empty() {
            return Err(invalid(format!("Install first: {}.", missing.join(", "))));
        }
        let base = self.dirs.root.join("ports").join("pengvin");
        let clone = base.join("PengVIn");
        std::fs::create_dir_all(&base)?;
        let log = base.join("install.log");
        let run = |cmd: &mut Command| -> Res<()> {
            let out = std::fs::File::create(&log)?;
            let mut child = cmd
                .env("PATH", &path)
                .env("XDG_DATA_HOME", data_home)
                .env_remove("DISPLAY")
                .env_remove("WAYLAND_DISPLAY")
                .stdin(Stdio::null())
                .stdout(out.try_clone()?)
                .stderr(out)
                .spawn()
                .map_err(|e| invalid(format!("Could not start the installer: {e}")))?;
            let start = Instant::now();
            let status = loop {
                if let Some(s) = child.try_wait()? {
                    break s;
                }
                if start.elapsed() > BUDGET {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(invalid("The installation took too long and was stopped. Try again."));
                }
                std::thread::sleep(Duration::from_millis(200));
            };
            if status.success() {
                return Ok(());
            }
            let text = std::fs::read_to_string(&log).unwrap_or_default();
            let last = text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("it stopped without a message");
            Err(invalid(format!("PengVIn could not be installed: {}. The full log is {}.", last.chars().take(200).collect::<String>(), log.display())))
        };
        if !clone.join("install.sh").is_file() {
            let _ = std::fs::remove_dir_all(&clone);
            run(Command::new(find_tool("rad", &path).unwrap_or_else(|| "rad".into())).args(["clone", "--scope", "followed", "--timeout", "90s", "--signed-refs-feature-level", "parent", &format!("rad:{RID}")]).arg(&clone))?;
        }
        run(Command::new("bash").arg(clone.join("install.sh")).current_dir(&clone))?;
        let exe = data_home.join("PengVIn/current/pengvin");
        if !exe.is_file() {
            return Err(invalid("The installer finished but PengVIn is not where it should be."));
        }
        self.register_port(super::port_store::InstalledPort {
            id: "pengvin".into(),
            name: "PengVIn".into(),
            url: format!("rad:{RID}"),
            exe: exe.display().to_string(),
            args: "gui".into(),
            standalone: true,
            folder: base.display().to_string(),
            home: String::new(),
            own_folder: false,
        })?;
        let launcher = self.launcher_get();
        Ok(PortInstalled { name: "PengVIn".into(), folder: data_home.join("PengVIn").display().to_string(), tag: "signed release".into(), launcher, note: "PengVIn updates itself through Radicle; open it from your application menu to set it up.".into() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_pengvin_repository_is_accepted() {
        assert!(is_pengvin("https://radicle.network/nodes/iris.radicle.network/rad%3Az2K8fticzSEZb5PF9YDFk2GHY3V3b") || is_pengvin("https://radicle.network/nodes/iris.radicle.network/rad:z2K8fticzSEZb5PF9YDFk2GHY3V3b"));
        assert!(is_pengvin("rad:z2K8fticzSEZb5PF9YDFk2GHY3V3b"));
        assert!(!is_pengvin("rad:z3otherrepositoryidxxxxxxxxxxxxx"));
        assert!(!is_pengvin("https://evil.example/rad:z2K8fticzSEZb5PF9YDFk2GHY3V3b"));
    }

    #[test]
    fn missing_tools_are_named_in_plain_words() {
        let dir = std::env::temp_dir().join(format!("hz-tools-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let said = missing_tools(&dir.display().to_string());
        assert_eq!(said.len(), 6);
        assert!(said[0].starts_with("Radicle"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
