//! The installed PengVIn, driven by its command line with `--json` (one event per line on its standard output).
use crate::mods::Mods;
use crate::request::Request;
use serde::Deserialize;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The game's program, by the name PengVIn looks for.
const GAME: &str = "game_scarlett_master.exe";
/// The launcher waits 20 seconds for the answer to a check; ours has to come before that.
const CHECK_WAIT: Duration = Duration::from_secs(15);
/// The end of a driver problem PengVIn reports, where it names the command that solves it.
const NEEDS_SETUP: &str = "pengvin setup";

pub struct PengVin {
    exe: PathBuf,
}

/// The answer to `pengvin run --dry-run --json`, or the refusal it prints instead when it cannot even plan the run.
#[derive(Deserialize)]
struct DryRun {
    problems: Option<Vec<Problem>>,
    message: Option<String>,
    #[serde(default)]
    config: Config,
}

#[derive(Default, Deserialize)]
struct Config {
    #[serde(default)]
    entries: Vec<Entry>,
}

/// One setting, with its value in effect.
#[derive(Deserialize)]
struct Entry {
    key: String,
    value: serde_json::Value,
}

/// The answer to a check.
#[derive(Debug, PartialEq, Eq)]
pub struct Answer {
    pub problems: Vec<String>,
    /// The folder PengVIn keeps the saves in.
    pub saves: Option<String>,
}

#[derive(Deserialize)]
struct Problem {
    message: String,
}

/// The events of `pengvin run --json` that matter here; PengVIn has more, and may add others.
#[derive(Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
enum Event {
    Started { log: Option<PathBuf> },
    Phase { phase: String, state: String },
    Shaders { done: u64, total: u64 },
    Refused { message: String },
    #[serde(other)]
    Other,
}

impl PengVin {
    /// PengVIn's installer always puts the build in use at `PengVIn/current` in the person's data folder.
    pub fn find() -> Result<Self, String> {
        let folder = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
        let data = folder("XDG_DATA_HOME").or_else(|| folder("HOME").map(|h| h.join(".local/share")));
        let exe = data.ok_or("The home folder is not known, so PengVIn cannot be found.")?.join("PengVIn/current/pengvin");
        if exe.is_file() { Ok(Self { exe }) } else { Err(format!("PengVIn is not installed: there is no {}.", exe.display())) }
    }

    fn command(&self, game: &Path) -> Command {
        let mut c = Command::new(&self.exe);
        without_appimage(&mut c);
        c.args(["run", "--json", "--game"]).arg(game).stdin(Stdio::null()).stdout(Stdio::piped());
        c
    }

    fn start(&self, mut command: Command) -> Result<Child, String> {
        command.spawn().map_err(|e| format!("PengVIn ({}) could not be started: {e}", self.exe.display()))
    }

    /// Whether this PengVIn has the game open already, for example from its own launcher.
    fn is_playing(&self) -> bool {
        // every build of this PengVIn is below the folder `current` is in
        let Some(builds) = self.exe.ancestors().nth(2).and_then(|d| d.canonicalize().ok()) else { return false };
        std::fs::read_dir("/proc").into_iter().flatten().flatten().any(|p| {
            // only one's own processes can be looked into, and only those matter
            std::fs::read_link(p.path().join("exe")).is_ok_and(|exe| exe.starts_with(&builds))
                && std::fs::read(p.path().join("cmdline")).is_ok_and(|c| c.split(|b| *b == 0).nth(1) == Some(b"title"))
        })
    }

    /// What keeps this game from running here, in PengVIn's own words. Changes nothing and opens no window.
    pub fn check(&self, game: &Path) -> Result<Answer, String> {
        let mut answer = self.dry_run(game)?;
        if self.is_playing() {
            answer.problems.insert(0, "PengVIn is already running the game. Close it first.".to_owned());
        }
        Ok(answer)
    }

    fn dry_run(&self, game: &Path) -> Result<Answer, String> {
        let mut command = self.command(game);
        command.arg("--dry-run");
        let mut child = self.start(command)?;
        // read on its own thread, so a full pipe cannot hold PengVIn and a silent PengVIn cannot hold us
        let (tx, rx) = std::sync::mpsc::channel();
        let out = child.stdout.take().ok_or("PengVIn's answer cannot be read.")?;
        std::thread::spawn(move || {
            let last = BufReader::new(out).split(b'\n').map_while(Result::ok).filter(|l| !l.trim_ascii().is_empty()).last();
            let _ = tx.send(last.unwrap_or_default());
        });
        let answer = rx.recv_timeout(CHECK_WAIT);
        let _ = child.kill();
        let _ = child.wait();
        read_dry_run(&answer.map_err(|_| "PengVIn did not answer in time. Try again.")?)
    }

    /// Runs the game with the plugins of the request and waits for it. The exit code is PengVIn's, which passes the game's own on.
    pub fn run(&self, request: &Request) -> Result<u8, String> {
        let game = &request.game.dir;
        let root = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("mods"))).ok_or("The folder of pengvin-core is not known.")?;
        let mods = Mods::prepare(root, game, &request.plugins).map_err(|e| format!("The mods could not be made ready for PengVIn: {e}"))?;
        // also without any plugin: the mods the person has in PengVIn's own folder are not part of what HorizonMods starts
        let mut folder = std::ffi::OsString::from("title.mods=");
        folder.push(mods.root());
        let mut command = self.command(game);
        command.arg("--set").arg(folder);
        let mut child = self.start(command)?;
        let out = child.stdout.take().ok_or("PengVIn's events cannot be read.")?;
        let (mut started, mut refused, mut log, mut percent) = (false, None, None, None);
        let over = AtomicBool::new(false);
        let status = std::thread::scope(|s| {
            for line in BufReader::new(out).split(b'\n').map_while(Result::ok) {
                match serde_json::from_slice(&line) {
                    // PengVIn can start the game again in the same run; the launcher hears of the first start only
                    Ok(Event::Phase { phase, state }) if phase == "title" && state == "started" && !started => {
                        started = true;
                        request.started(&game.join(GAME));
                        // the player hears how the mods went when they load, not when the game is over
                        s.spawn(|| {
                            while !mods.are_loaded() && !over.load(Ordering::Relaxed) {
                                std::thread::sleep(Duration::from_millis(100));
                            }
                            for (mod_id, result) in mods.outcome() {
                                request.plugin(&mod_id, &result);
                            }
                        });
                    }
                    Ok(Event::Shaders { done, total }) if !started => {
                        let now = (done * 100).checked_div(total).unwrap_or(100);
                        if percent != Some(now) {
                            percent = Some(now);
                            request.status(&format!("PengVIn is preparing the shaders: {now}%. The first time takes a while."));
                        }
                    }
                    Ok(Event::Refused { message }) => refused = refused.take().or(Some(message)),
                    Ok(Event::Started { log: l }) => log = l,
                    _ => {}
                }
            }
            let status = wait(&mut child);
            over.store(true, Ordering::Relaxed);
            status
        })?;
        if !started {
            let why = refused.map(|m| for_player(&m)).unwrap_or_else(|| {
                let log = log.map(|l: PathBuf| format!(" Its log is {}.", l.display())).unwrap_or_default();
                format!("PengVIn stopped before the game started ({status}).{log}")
            });
            return Err(why);
        }
        Ok(status.code().and_then(|c| u8::try_from(c).ok()).unwrap_or(1))
    }
}

/// HorizonMods can run as an AppImage, which points library and data paths at itself. PengVIn is not part of it and must
/// get the system's own. (An empty part would mean the current folder.)
fn without_appimage(command: &mut Command) {
    let Some(mount) = std::env::var("APPDIR").ok().filter(|d| d.len() > 1) else { return };
    for (key, value) in std::env::vars_os() {
        let Some(value) = value.to_str().filter(|v| v.contains(&mount)) else { continue };
        let left: Vec<&str> = value.split(':').filter(|p| !p.is_empty() && !p.starts_with(&mount)).collect();
        if left.is_empty() { command.env_remove(key) } else { command.env(key, left.join(":")) };
    }
    command.env_remove("APPDIR").env_remove("APPIMAGE");
}

fn wait(child: &mut Child) -> Result<std::process::ExitStatus, String> {
    child.wait().map_err(|e| format!("PengVIn's end could not be waited for: {e}"))
}

fn read_dry_run(line: &[u8]) -> Result<Answer, String> {
    let bad = "PengVIn did not say whether it can run the game. Update PengVIn, or install it again.";
    let answer: DryRun = serde_json::from_slice(line).map_err(|_| bad)?;
    let saves = answer.config.entries.iter().find(|e| e.key == "paths.saves").and_then(|e| e.value.as_str()).map(str::to_owned);
    let problems = match (answer.problems, answer.message) {
        (Some(problems), _) => problems.iter().map(|p| for_player(&p.message)).collect(),
        (None, Some(message)) => vec![for_player(&message)],
        (None, None) => return Err(bad.to_owned()),
    };
    Ok(Answer { problems, saves })
}

/// PengVIn's message, with what to do about it when PengVIn's setup is the answer.
fn for_player(message: &str) -> String {
    if message.contains(NEEDS_SETUP) {
        return format!("PengVIn's graphics driver is not ready. Open PengVIn Launcher and install its graphics components. ({message})");
    }
    message.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dry_run_is_read_whether_pengvin_plans_the_run_or_refuses_it() {
        let read = |s: &str| read_dry_run(s.as_bytes()).map(|a| a.problems);
        assert_eq!(read(r#"{"command":"x","problems":[],"unset":[]}"#), Ok(vec![]));
        assert_eq!(read(r#"{"problems":[{"code":13,"kind":"game","message":"no game"}]}"#), Ok(vec!["no game".to_owned()]));
        assert_eq!(read(r#"{"event":"refused","kind":"config","code":2,"message":"bad key"}"#), Ok(vec!["bad key".to_owned()]));
        assert!(read(r#"{"problems":[{"message":"no patched RADV at /x: pengvin setup builds it"}]}"#).unwrap()[0].starts_with("PengVIn's graphics driver is not ready"));
        assert!(read("").is_err() && read("{}").is_err(), "no answer is not a yes");
        let full = br#"{"problems":[],"config":{"entries":[{"key":"title.skip","source":"default","value":true},{"key":"paths.saves","source":"config.toml","value":"/s"}]}}"#;
        assert_eq!(read_dry_run(full).unwrap().saves.as_deref(), Some("/s"));
    }
}
