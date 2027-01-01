//! All application logic. It knows nothing about Tauri: the shell hands it a `Notifier` and the
//! system seams in `Deps`, so every command can be exercised in tests without a window.
mod news;
pub mod account;
mod browser;
pub mod api;
pub mod apply;
pub mod bisect;
pub mod catalog;
mod cnf;
mod core_api;
pub mod deeplink;
pub mod demo;
pub mod dto;
pub mod game;
pub mod keyring;
pub mod index;
pub mod launcher;
pub mod library;
pub mod loadouts;
pub mod options;
pub mod paths;
pub mod placed;
pub mod plugin_loader;
pub mod port_install;
pub mod port_pengvin;
pub mod port_store;
pub mod ports;
pub mod sequence;
pub mod settings;
pub mod saves_find;
pub mod snapshots;
pub mod social;
pub mod revoked;
pub mod scan;
pub mod time;
pub mod transfers;
pub mod updates;
pub mod verify;
pub mod workshop;

use crate::error::invalid;
use api::{Api, ReqwestApi};
use hz_atlas::Verifier;
use hz_kernel::{AppError, Clock, ErrorCode, SystemClock};
use hz_locate::{GameSpec, LaunchPlan, Probe, ProcessList, SystemProbe};
use hz_vault::{Vault, VaultError};
use hz_wire::{Config, HttpClient, Queue, ReqwestClient};
use paths::Dirs;
use serde::Serialize;
use serde_json::Value;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

pub type Res<T> = Result<T, AppError>;

/// Where UI events go (`hz://<name>`); the shell implements it with Tauri events.
pub trait Notifier: Send + Sync {
    fn emit(&self, event: &str, payload: Value);
}

/// A started game process; `wait_success` blocks until it exits and says whether it ended cleanly.
pub trait GameProcess: Send {
    fn wait_success(&mut self) -> bool;
}

pub trait Spawner: Send + Sync {
    fn spawn(&self, plan: &LaunchPlan) -> std::io::Result<Box<dyn GameProcess>>;
    /// Runs a program without a window and returns what it printed; one that has not ended after `wait` is stopped.
    fn ask(&self, plan: &LaunchPlan, wait: std::time::Duration) -> std::io::Result<Vec<u8>>;
    /// Whether this system can run the file by itself, with no launcher; else what to do about it.
    fn can_start(&self, _exe: &std::path::Path) -> Result<(), &'static str> {
        Ok(())
    }
}

const NEEDS_RUNNER: &str = "The game is a Windows program, so Linux needs something to run it. Set a Launcher in Settings, for example wine or a Proton wrapper, and HorizonMods starts the game through it with your mods in place.";

struct StdSpawner;

struct StdProcess(std::process::Child);

impl GameProcess for StdProcess {
    fn wait_success(&mut self) -> bool {
        self.0.wait().is_ok_and(|s| s.success())
    }
}

impl Spawner for StdSpawner {
    fn spawn(&self, plan: &LaunchPlan) -> std::io::Result<Box<dyn GameProcess>> {
        self.can_start(&plan.exe).map_err(std::io::Error::other)?;
        Ok(Box::new(StdProcess(plan.to_command().spawn()?)))
    }

    /// Linux cannot run a Windows program by itself, so that is said instead of "Exec format error".
    fn can_start(&self, exe: &std::path::Path) -> Result<(), &'static str> {
        if cfg!(not(windows)) && exe.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) { Err(NEEDS_RUNNER) } else { Ok(()) }
    }

    fn ask(&self, plan: &LaunchPlan, wait: std::time::Duration) -> std::io::Result<Vec<u8>> {
        use std::io::Read;
        use std::process::Stdio;
        let mut c = plan.to_command();
        c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        let mut child = c.spawn()?;
        let (tx, rx) = std::sync::mpsc::channel();
        if let Some(out) = child.stdout.take() {
            // on its own thread: a program that prints nothing and never ends must not hold this one
            std::thread::spawn(move || {
                let mut text = Vec::new();
                let _ = out.take(64 * 1024).read_to_end(&mut text);
                let _ = tx.send(text);
            });
        }
        let out = rx.recv_timeout(wait);
        let _ = child.kill();
        let _ = child.wait();
        out.map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "it did not answer in time"))
    }
}

#[cfg(any(windows, target_os = "linux"))]
fn system_processes() -> Arc<dyn ProcessList + Send + Sync> {
    Arc::new(hz_locate::process::SystemProcesses)
}

/// Without a process list nothing counts as running (macOS is not supported).
#[cfg(not(any(windows, target_os = "linux")))]
fn system_processes() -> Arc<dyn ProcessList + Send + Sync> {
    struct None_;
    impl ProcessList for None_ {
        fn running_exes(&self) -> Vec<String> {
            Vec::new()
        }
    }
    Arc::new(None_)
}

/// Every outside-world seam; `Deps::system` is the production wiring.
pub struct Deps {
    pub notifier: Arc<dyn Notifier>,
    pub api: Arc<dyn Api>,
    pub http: Arc<dyn HttpClient>,
    pub clock: Arc<dyn Clock>,
    pub procs: Arc<dyn ProcessList + Send + Sync>,
    pub probe: Arc<dyn Probe + Send + Sync>,
    pub spawner: Arc<dyn Spawner>,
    pub verifier: Verifier,
    /// Keys of the signed mod index; empty in release builds until the production key exists (the index is then off).
    pub index_verifier: hz_index::IndexVerifier,
    /// Where the key of the saved sign-in is kept (Linux).
    pub keys: Arc<dyn keyring::KeyStore>,
}

impl Deps {
    pub fn system(notifier: Arc<dyn Notifier>) -> Res<Self> {
        Ok(Self {
            notifier,
            api: Arc::new(ReqwestApi::new()?),
            http: Arc::new(ReqwestClient::new()?),
            clock: Arc::new(SystemClock),
            procs: system_processes(),
            probe: Arc::new(SystemProbe),
            spawner: Arc::new(StdSpawner),
            verifier: Verifier::embedded()?,
            index_verifier: hz_index::IndexVerifier::embedded()?,
            keys: keyring::system(),
        })
    }
}

pub struct Backend {
    pub(crate) dirs: Dirs,
    pub(crate) vault: Mutex<Vault>,
    pub(crate) deps: Deps,
    pub(crate) spec: GameSpec,
    pub(crate) index: hz_index::IndexCache,
    pub(crate) seal_key: keyring::KeyCell,
    pub(crate) game: Mutex<game::GameCache>,
    /// The first look for the game, which the first answer about it waits for.
    first_scan: std::sync::Once,
    pub(crate) launch: Mutex<apply::LaunchCtl>,
    pub(crate) queue: Queue,
    pub(crate) book: Mutex<transfers::Book>,
    /// Downloads that were running when the app closed: row, mod and version. They go on once the index is read.
    pub(crate) unfinished: Mutex<Vec<(i64, String, String)>>,
    /// Held while a port is installed, updated or taken off: these share folders.
    pub(crate) ports: Mutex<()>,
    /// The person asked to stop the port download that is running.
    pub(crate) port_cancel: AtomicBool,
    pub(crate) online: AtomicBool,
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A poisoned lock means another thread panicked; the state is still usable and the app must keep going.
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Opens the database; a damaged file (not one that is only out of reach now) is moved aside so the app (and Reset to stock) keeps working.
fn open_vault(path: &Path, now: i64) -> Res<(Vault, Option<String>)> {
    let copy = path.with_extension("copy.db");
    Ok(match Vault::open(path) {
        Ok(v) => {
            // the library as it was at the last start, for the day this file is damaged
            let _ = v.copy_to(&copy, &[account::TOKEN_KEY]);
            (v, None)
        }
        Err(e @ VaultError::TooNew { .. }) => (Vault::open_in_memory()?, Some(format!("{e}. Using a temporary library for this session."))),
        Err(e) if e.is_out_of_reach() => (Vault::open_in_memory()?, Some(format!("The library database could not be opened ({e}). Nothing in it was changed. Using a temporary library for this session: close HorizonMods, make sure the disk is not full and nothing else uses the file, then start it again."))),
        Err(e) => {
            let aside = path.with_extension(format!("corrupt-{now}.db"));
            let moved = std::fs::rename(path, &aside).is_ok();
            for ext in ["db-wal", "db-shm"] {
                // what was written last may be in these, so they stay with the old file
                let _ = std::fs::rename(path.with_extension(ext), aside.with_extension(ext));
            }
            let had_copy = moved && copy.is_file() && std::fs::copy(&copy, path).is_ok();
            if had_copy {
                if let Ok(v) = Vault::open(path) {
                    return Ok((v, Some(format!("The library database was damaged ({e}). Your library is back as it was when HorizonMods last started; sign in again if you had an account. The old file is kept as {}.", aside.display()))));
                }
                let _ = std::fs::remove_file(path);
            }
            match (moved, Vault::open(path)) {
                (true, Ok(v)) => (v, Some(format!("The library database was damaged ({e}); a fresh one was created and the old file kept as {}.", aside.display()))),
                _ => (Vault::open_in_memory()?, Some(format!("The library database could not be opened ({e}). Using a temporary library for this session."))),
            }
        }
    })
}

fn without_home(line: &str) -> String {
    let Some(home) = std::env::home_dir() else { return hide_names(line) };
    let names = [Some(home.display().to_string()), hz_locate::short_name(&home)];
    hide_names(&names.into_iter().flatten().filter(|h| h.len() > 3).fold(line.to_owned(), |line, h| hide_home(&line, &h, cfg!(windows))))
}

fn is_slash(c: char) -> bool {
    c == '/' || c == '\\'
}

/// What is left of `at` after this path, or None when it does not start with it: either slash, any number of them, any letter case.
fn after_path<'a>(mut at: &'a str, path: &str) -> Option<&'a str> {
    for h in path.chars() {
        let c = at.chars().next()?;
        if is_slash(h) && is_slash(c) {
            at = at.trim_start_matches(is_slash);
        } else if c.to_lowercase().eq(h.to_lowercase()) {
            at = &at[c.len_utf8()..];
        } else {
            return None;
        }
    }
    Some(at)
}

/// `line` without the names of other people in paths: someone else's user folder, an old one on another drive, a USB disk on Linux.
fn hide_names(line: &str) -> String {
    let (mut out, mut rest, mut before) = (String::with_capacity(line.len()), line, ' ');
    while let Some(c) = rest.chars().next() {
        let marks: &[&str] = match before {
            ':' => &["/users/"],
            b if b.is_alphanumeric() || is_slash(b) || "~.-_".contains(b) => &[],
            _ => &["/home/", "/run/media/", "/media/"],
        };
        let Some(left) = is_slash(c).then(|| marks.iter().find_map(|m| after_path(rest, m))).flatten() else {
            out.push(c);
            before = c;
            rest = &rest[c.len_utf8()..];
            continue;
        };
        // a name can hold spaces, so it goes on to the next slash; with none in this path it ends at the first space
        let end = left.find(|c| is_slash(c) || "\"<>|:*?\n\r".contains(c)).filter(|&i| left[i..].starts_with(is_slash));
        let end = end.or_else(|| left.find(|c: char| c.is_whitespace() || "\"'<>|:*?,;".contains(c))).unwrap_or(left.len());
        let name = &left[..end];
        out.push_str(&rest[..rest.len() - left.len()]);
        out.push_str(if name.is_empty() || ["public", "default", "all users"].contains(&name.to_lowercase().as_str()) { name } else { "(name)" });
        (before, rest) = (')', &left[end..]);
    }
    out
}

/// `line` with every spelling of the home folder as ~. On Windows git and cores write the same folder with other slashes,
/// with every backslash doubled (JSON), or in other letter case.
fn hide_home(line: &str, home: &str, windows: bool) -> String {
    if !windows {
        return line.replace(home, "~");
    }
    let (mut out, mut rest) = (String::with_capacity(line.len()), line);
    while let Some(c) = rest.chars().next() {
        if let Some(left) = after_path(rest, home) {
            out.push('~');
            rest = left;
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

impl Backend {
    pub fn open(root: &Path, deps: Deps) -> Res<Arc<Self>> {
        let dirs = Dirs::create(root)?;
        let (vault, warning) = open_vault(&dirs.db, deps.clock.now_unix())?;
        let (tx, rx) = mpsc::channel();
        let queue = Queue::new(Arc::clone(&deps.http), Config::default(), 3, move |ev| {
            // The receiver only disappears at shutdown, when nobody needs the event any more.
            let _ = tx.send(ev);
        });
        let spec = vault.setting("game.spec").ok().flatten().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        // tests use a PC build name: the default names the console build, which needs a port to run
        #[cfg(test)]
        let spec = GameSpec { exe_name: "Game.exe".into(), ..spec };
        let me = Arc::new(Self {
            dirs,
            vault: Mutex::new(vault),
            deps,
            spec,
            index: hz_index::IndexCache::default(),
            seal_key: keyring::KeyCell::default(),
            game: Mutex::default(),
            first_scan: std::sync::Once::new(),
            launch: Mutex::default(),
            queue,
            book: Mutex::default(),
            unfinished: Mutex::default(),
            ports: Mutex::default(),
            port_cancel: AtomicBool::new(false),
            online: AtomicBool::new(true),
        });
        if let Some(w) = warning {
            me.notice("database", &w);
        }
        me.recover_ledgers();
        me.recover_replaced();
        me.recover_saves();
        me.load_transfer_history();
        spawn_pump(Arc::downgrade(&me), rx);
        Ok(me)
    }

    pub(crate) fn vault(&self) -> MutexGuard<'_, Vault> {
        lock(&self.vault)
    }

    pub(crate) fn now(&self) -> i64 {
        self.deps.clock.now_unix()
    }

    pub(crate) fn emit<T: Serialize>(&self, event: &str, payload: &T) {
        if let Ok(v) = serde_json::to_value(payload) {
            self.deps.notifier.emit(event, v);
        }
    }

    /// Leaves a message for the person, shown once by the UI; failing to store it must not break the caller.
    pub(crate) fn notice(&self, kind: &str, body: &str) {
        self.log(&format!("{kind}: {body}"));
        let _ = self.vault().add_notice(kind, body, self.now());
    }

    fn log_file(&self) -> std::path::PathBuf {
        self.dirs.root.join("logs").join("horizonmods.log")
    }

    /// One line in a small log of what went wrong, for a report. The home folder, which holds the person's name, is written as ~,
    /// and the names of other user folders as (name).
    pub(crate) fn log(&self, line: &str) {
        use std::io::Write;
        const MAX: u64 = 256 * 1024;
        let file = self.log_file();
        let _ = std::fs::create_dir_all(file.parent().unwrap_or(&file));
        if std::fs::metadata(&file).is_ok_and(|m| m.len() > MAX) {
            let _ = std::fs::rename(&file, file.with_extension("old.log"));
        }
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&file) {
            let _ = writeln!(f, "{} {}", time::iso_utc(self.now()), without_home(line).replace(['\n', '\r'], " "));
        }
    }

    /// The version, the system and the end of the log, to paste into a report.
    pub fn report_text(&self) -> String {
        const LINES: usize = 60;
        let log = std::fs::read_to_string(self.log_file()).unwrap_or_default();
        let lines: Vec<&str> = log.lines().collect();
        let tail = lines[lines.len().saturating_sub(LINES)..].join("\n");
        let build = self.active_install().ok().and_then(|i| i.dto.build).unwrap_or_else(|| "unknown".into());
        // which mods were in, in load order: the first thing a creator asks about a crash
        let on: Vec<String> = self.library_list().unwrap_or_default().iter().filter(|m| m.enabled).map(|m| format!("{} {}", m.ident, m.rev)).collect();
        let mods = if on.is_empty() { "none".to_owned() } else { on.join(", ") };
        format!("HorizonMods {}\nSystem: {} {}\nGame build: {build}\nMods switched on, in load order: {mods}\n\n{}", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH, if tail.is_empty() { "The log is empty." } else { &tail })
    }

    /// Messages not shown yet, oldest first. The UI shows each once, then marks it read.
    pub fn notices_unread(&self) -> Res<Vec<dto::LocalNotice>> {
        let mut list: Vec<dto::LocalNotice> = self.vault().notices(true)?.into_iter()
            .map(|n| dto::LocalNotice { id: n.id, kind: n.kind, body: n.body, created_at: time::iso_utc(n.created_at) })
            .collect();
        list.reverse();
        Ok(list)
    }

    pub fn notices_read(&self, ids: &[i64]) -> Res<()> {
        let vault = self.vault();
        for id in ids {
            vault.mark_notice_read(*id)?;
        }
        Ok(())
    }

    pub(crate) fn kv(&self, key: &str) -> Option<String> {
        self.vault().setting(key).ok().flatten()
    }

    pub(crate) fn set_kv(&self, key: &str, value: &str) -> Res<()> {
        Ok(self.vault().set_setting(key, value)?)
    }

    pub(crate) fn kv_json<T: serde::de::DeserializeOwned>(&self, key: &str) -> Option<T> {
        self.kv(key).and_then(|s| serde_json::from_str(&s).ok())
    }

    pub(crate) fn set_kv_json<T: Serialize>(&self, key: &str, value: &T) -> Res<()> {
        let s = serde_json::to_string(value).map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?;
        self.set_kv(key, &s)
    }

    /// Background work that must not block the window: game scan, Atlas refresh, Workshop polling.
    pub fn start_background(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        let me = Weak::clone(&weak);
        // on its own: it may wait for the person to unlock their password store
        std::thread::spawn(move || {
            if let Some(b) = me.upgrade() {
                b.unlock_saved_sign_in(account::TOKEN_KEY);
            }
        });
        std::thread::spawn(move || {
            if let Some(b) = weak.upgrade() {
                b.first_scan(); // before the network, which may be slow or away
                let _ = b.refresh_atlas();
                let _ = b.trust_refresh(); // before anything is verified against it
                let _ = b.index_refresh();
                let _ = b.rescan();
                b.take_out_revoked();
                b.hold_adult_mods();
                b.continue_downloads();
            }
            loop {
                std::thread::sleep(Duration::from_secs(30));
                let Some(b) = weak.upgrade() else { return };
                b.tick();
            }
        });
    }

    fn first_scan(&self) {
        self.first_scan.call_once(|| {
            if let Err(e) = self.rescan() {
                self.log(&format!("the game could not be looked for: {}", crate::error::user_message(&e)));
            }
        });
    }

    /// What the UI asks for: never "no game" only because nobody has looked yet.
    pub fn game_status_found(&self) -> dto::GameStatus {
        self.first_scan();
        self.game_status()
    }

    fn tick(&self) {
        if !self.is_online() {
            let _ = self.refresh_atlas();
        }
        if !self.launch_busy() {
            self.take_out_revoked();
            self.hold_adult_mods(); // also once the game is closed
        }
        self.poll_workshop();
        self.count_playtime();
        self.index_refresh_if_due();
        self.auto_update_if_due();
    }
}

fn spawn_pump(weak: Weak<Backend>, rx: Receiver<hz_wire::Event>) {
    std::thread::spawn(move || {
        while let Ok(ev) = rx.recv() {
            let Some(b) = weak.upgrade() else { return };
            b.on_wire_event(ev);
        }
    });
}

pub(crate) fn require_ident(ident: &str) -> Res<()> {
    let part = |p: &str, max: usize| {
        let mut cs = p.chars();
        (2..=max).contains(&p.len())
            && cs.next().is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            && cs.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    };
    if ident.split_once('/').is_some_and(|(a, b)| part(a, 39) && part(b, 49)) {
        Ok(())
    } else {
        Err(invalid(format!("\"{ident}\" is not a valid mod id (expected owner/name).")))
    }
}

pub(crate) fn require_rev(rev: &str) -> Res<semver::Version> {
    semver::Version::parse(rev).map_err(|_| invalid(format!("\"{rev}\" is not a valid version.")))
}

#[cfg(test)]
mod tests;

/// {mime, data} from the gateway as a data address; only PNG and JPEG are accepted.
pub(crate) fn data_url(v: &serde_json::Value) -> Res<String> {
    match (v["mime"].as_str(), v["data"].as_str()) {
        (Some(m @ ("image/png" | "image/jpeg")), Some(d)) => Ok(format!("data:{m};base64,{d}")),
        _ => Err(invalid("The server sent something unexpected.")),
    }
}
