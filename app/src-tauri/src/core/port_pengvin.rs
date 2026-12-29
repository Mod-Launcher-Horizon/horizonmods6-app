//! PengVIn, a Linux-only port that lives on Radicle and is built from source by its own signed `install.sh` (the author's script
//! checks the release signature, builds and installs under `~/.local/share/PengVIn`). Only this one repository id is accepted:
//! HorizonMods never runs an install script for any other address. The script is told there is no screen, so it does not open
//! PengVIn by itself, and the person confirms first.
//!
//! The game is run through `pengvin-core` (the crate `hz-pengvin`), a small core of ours that this app carries and keeps in
//! `cores/pengvin`. It drives whichever PengVIn is installed there, so one the person installed themselves works the same.
use super::port_install::{PortInstalled, PortPlan};
use super::{Backend, Res};
use crate::error::invalid;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const RID: &str = "z2K8fticzSEZb5PF9YDFk2GHY3V3b";
/// `pengvin-core`, built by `build.rs`; empty where PengVIn does not run.
const CORE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/pengvin-core"));
const CORE_NAME: &str = "pengvin-core";
const CORE_FILE: &str = include_str!("../../../crates/hz-pengvin/package/horizon-core.json");
const ID: &str = "pengvin";
/// Where PengVIn's installer puts the build in use, below the person's data folder. `pengvin-core` looks there too.
const PROGRAM: &str = "PengVIn/current/pengvin";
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

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

fn data_home() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(".local/share"))
}

/// The PengVIn on this PC, whoever installed it.
pub(crate) fn installed() -> Option<PathBuf> {
    installed_in(&data_home())
}

fn installed_in(data_home: &Path) -> Option<PathBuf> {
    Some(data_home.join(PROGRAM)).filter(|p| cfg!(target_os = "linux") && p.is_file())
}

/// Writes a program of ours, or leaves it when it is the same. The new one takes the old one's place whole, so this also works
/// while the old one runs.
fn put_program(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if std::fs::read(path).is_ok_and(|b| b == bytes) {
        return super::port_install::make_runnable(path);
    }
    let part = path.with_extension("part");
    std::fs::write(&part, bytes)?;
    super::port_install::make_runnable(&part)?;
    std::fs::rename(&part, path)
}

/// Stops a program that leads a process group, and what it started.
fn stop(child: &mut std::process::Child) {
    if cfg!(unix) {
        let _ = Command::new("kill").args(["-KILL", "--", &format!("-{}", child.id())]).stderr(Stdio::null()).status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

impl Backend {
    fn pengvin_core_dir(&self) -> PathBuf {
        self.dirs.root.join("cores").join(ID)
    }

    fn pengvin_core_put(&self) -> Res<PathBuf> {
        if CORE.is_empty() {
            return Err(invalid("This build of HorizonMods cannot run the game through PengVIn."));
        }
        let dir = self.pengvin_core_dir();
        std::fs::create_dir_all(&dir)?;
        let exe = dir.join(CORE_NAME);
        put_program(&exe, CORE)?;
        super::paths::write_atomic(&dir.join(super::core_api::FILE), CORE_FILE.as_bytes())?;
        Ok(exe)
    }

    /// Before a launch: brings `pengvin-core` to this app's version, and moves a PengVIn that was added before there was one
    /// (its own window was the launcher) over to it.
    pub(crate) fn pengvin_core_renew(&self) -> Res<()> {
        let launcher = self.launcher_get();
        let Some(port) = self.port_list().into_iter().find(|p| p.id == ID && p.exe == launcher.exe && p.args == launcher.args) else { return Ok(()) };
        if CORE.is_empty() {
            return Ok(());
        }
        if Path::new(&port.exe).starts_with(self.pengvin_core_dir()) {
            return self.pengvin_core_put().map(|_| ());
        }
        if port.args != "gui" {
            return Ok(());
        }
        self.pengvin_register()?;
        // the checkout that install made; PengVIn keeps its own
        let _ = std::fs::remove_dir_all(self.dirs.root.join("ports").join(ID));
        Ok(())
    }

    /// Makes PengVIn, through `pengvin-core`, the port in use. PengVIn itself is the person's: taking the port off leaves it.
    fn pengvin_register(&self) -> Res<()> {
        let exe = self.pengvin_core_put()?;
        self.register_port(super::port_store::InstalledPort {
            id: ID.into(),
            name: "PengVIn".into(),
            url: format!("rad:{RID}"),
            exe: exe.display().to_string(),
            args: "horizon-core run".into(),
            standalone: true,
            folder: String::new(),
            home: String::new(),
            own_folder: true,
        })
    }

    fn pengvin_added(&self, data_home: &Path, tag: &str) -> Res<PortInstalled> {
        self.pengvin_register()?;
        Ok(PortInstalled {
            name: "PengVIn".into(),
            folder: data_home.join("PengVIn").display().to_string(),
            tag: tag.into(),
            launcher: self.launcher_get(),
            note: "Launch starts the game through it, with your mods. For its graphics driver, settings and updates, open PengVIn Launcher from your application menu.".into(),
        })
    }

    /// Uses the PengVIn that is on this PC already.
    pub(crate) fn pengvin_use_installed(&self) -> Res<PortInstalled> {
        self.pengvin_use_installed_in(&data_home())
    }

    pub(crate) fn pengvin_use_installed_in(&self, data_home: &Path) -> Res<PortInstalled> {
        if installed_in(data_home).is_none() {
            return Err(invalid(format!("PengVIn is not installed: there is no {}. Install it here, or with its own installer.", data_home.join(PROGRAM).display())));
        }
        self.pengvin_added(data_home, "local")
    }

    pub(crate) fn pengvin_plan(&self) -> Res<PortPlan> {
        if !cfg!(target_os = "linux") {
            return Err(invalid("PengVIn runs on Linux only."));
        }
        Ok(PortPlan { asset: "PengVIn (built from its signed source)".into(), size: 0, tag: "signed release".into(), verified: true, source: true })
    }

    /// Clones the repository with Radicle, runs the author's installer, then makes the installed program the launcher.
    pub(crate) fn pengvin_install(&self) -> Res<PortInstalled> {
        self.pengvin_install_with(&home(), &data_home(), &std::env::var("PATH").unwrap_or_default())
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
            hz_locate::launch::without_appimage(cmd);
            // a group of its own, so that stopping it also stops the build it runs
            #[cfg(unix)]
            std::os::unix::process::CommandExt::process_group(cmd, 0);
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
                if self.port_cancel.load(std::sync::atomic::Ordering::SeqCst) {
                    stop(&mut child);
                    return Err(invalid("The installation was stopped. PengVIn was not installed."));
                }
                if start.elapsed() > BUDGET {
                    stop(&mut child);
                    return Err(invalid("The installation took too long and was stopped. Try again."));
                }
                std::thread::sleep(Duration::from_millis(200));
            };
            if status.success() {
                return Ok(());
            }
            let text = std::fs::read(&log).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
            let last = text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("it stopped without a message");
            Err(invalid(format!("PengVIn could not be installed: {}. The full log is {}.", last.chars().take(200).collect::<String>(), log.display())))
        };
        if !clone.join("install.sh").is_file() {
            let _ = std::fs::remove_dir_all(&clone);
            run(Command::new(find_tool("rad", &path).unwrap_or_else(|| "rad".into())).args(["clone", "--scope", "followed", "--timeout", "90s", "--signed-refs-feature-level", "parent", &format!("rad:{RID}")]).arg(&clone))?;
        }
        run(Command::new("bash").arg(clone.join("install.sh")).current_dir(&clone))?;
        if installed_in(data_home).is_none() {
            return Err(invalid("The installer finished but PengVIn is not where it should be."));
        }
        // its installer keeps a checkout of its own; only a failed install needs this one again
        let _ = std::fs::remove_dir_all(&clone);
        self.pengvin_added(data_home, "signed release")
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
