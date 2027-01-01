//! Backend behaviour end to end, with every outside seam faked: no window, network or real game.
use super::api::ApiRequest;
use super::dto::{AtlasState, LaunchMode, LaunchPhase, TransferState, WorkshopStatus};
use super::*;
use crate::error::offline;
use hz_bench::{FakeClock, PackFolder};
use hz_locate::{Probe, ProcessList};
use hz_wire::HttpResponse;
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::io::Cursor;
use std::path::PathBuf;

mod placed;

#[derive(Default)]
struct Rec(Mutex<Vec<(String, Value)>>);

impl Notifier for Rec {
    fn emit(&self, event: &str, payload: Value) {
        lock(&self.0).push((event.to_owned(), payload));
    }
}

#[derive(Default)]
struct FakeApi {
    routes: Mutex<Vec<(String, Result<String, AppError>)>>,
    seen: Mutex<Vec<String>>,
    /// The body of every request that had one, as text, in order.
    bodies: Mutex<Vec<String>>,
}

impl FakeApi {
    /// `needle` is part of the address; "guest " before it answers only requests without the sign-in.
    fn on(&self, needle: &str, resp: Result<String, AppError>) {
        lock(&self.routes).push((needle.to_owned(), resp));
    }
}

impl Api for FakeApi {
    fn call(&self, req: ApiRequest) -> Result<String, AppError> {
        lock(&self.seen).push(format!("{} {}", req.method, req.url));
        if let Some((_, body)) = &req.body {
            lock(&self.bodies).push(String::from_utf8_lossy(body).into_owned());
        }
        lock(&self.routes).iter().rev().find(|(n, _)| n.strip_prefix("guest ").map_or(req.url.contains(n.as_str()), |n| req.token.is_none() && req.url.contains(n))).map(|(_, r)| r.clone()).unwrap_or_else(|| Err(offline("no route")))
    }
}

#[derive(Default)]
struct FakeHttp(Mutex<HashMap<String, Vec<u8>>>, /** The next answer comes once something is sent here. */ Mutex<Option<std::sync::mpsc::Receiver<()>>>);

impl HttpClient for FakeHttp {
    fn get(&self, url: &str, range_from: u64) -> hz_wire::Result<HttpResponse> {
        let silent = lock(&self.1).take();
        if let Some(until) = silent {
            let _ = until.recv();
        }
        let bytes = lock(&self.0).get(url).cloned().ok_or(hz_wire::WireError::Status(404))?;
        if bytes.is_empty() {
            return Err(hz_wire::WireError::Status(403)); // a link that ran out
        }
        let from = range_from as usize;
        Ok(HttpResponse { status: if from == 0 { 200 } else { 206 }, length: None, body: Box::new(Cursor::new(bytes[from..].to_vec())) })
    }
}

#[derive(Default)]
struct Procs(Mutex<Vec<String>>);

impl ProcessList for Procs {
    fn running_exes(&self) -> Vec<String> {
        lock(&self.0).clone()
    }
}

/// Reads the real disk but pretends `ProgramData` is a scratch folder holding an Epic manifest.
struct DiskProbe(PathBuf);

impl Probe for DiskProbe {
    fn read_text(&self, p: &std::path::Path) -> std::io::Result<String> {
        std::fs::read_to_string(p)
    }
    fn list_dir(&self, p: &std::path::Path) -> std::io::Result<Vec<PathBuf>> {
        std::fs::read_dir(p)?.map(|e| e.map(|e| e.path())).collect()
    }
    fn is_file(&self, p: &std::path::Path) -> bool {
        p.is_file()
    }
    fn registry_string(&self, _: &str, _: &str) -> Option<String> {
        None
    }
    fn env_var(&self, name: &str) -> Option<String> {
        (name == "ProgramData").then(|| self.0.display().to_string())
    }
}

/// The game "crashes" when this file exists in its folder; decided from the launch plan like a real run would be.
struct FakeSpawner {
    cannot_start: std::sync::atomic::AtomicBool,
    crash_when_exists: Mutex<Option<String>>,
    started: Mutex<Vec<PathBuf>>,
    args: Mutex<Vec<Vec<String>>>,
    /// The launcher stays open while this program, the game, runs.
    plays: Mutex<Option<(Arc<Procs>, String)>>,
    /// What a core answers to a check, and what it writes into the events file of its request while it runs.
    core: Mutex<(String, String)>,
    requests: Mutex<Vec<serde_json::Value>>,
}

impl FakeSpawner {
    fn request(plan: &hz_locate::LaunchPlan) -> Option<serde_json::Value> {
        serde_json::from_slice(&std::fs::read(plan.env.get("HORIZON_CORE_REQUEST")?).ok()?).ok()
    }
}

struct FakeProc(bool, Option<(Arc<Procs>, String)>);

impl GameProcess for FakeProc {
    fn wait_success(&mut self) -> bool {
        if let Some((procs, game)) = &self.1 {
            *lock(&procs.0) = vec![game.clone()];
            std::thread::sleep(std::time::Duration::from_millis(300));
            lock(&procs.0).clear();
        }
        self.0
    }
}

impl Spawner for FakeSpawner {
    fn can_start(&self, _: &Path) -> Result<(), &'static str> {
        if self.cannot_start.load(std::sync::atomic::Ordering::SeqCst) { Err(super::NEEDS_RUNNER) } else { Ok(()) }
    }

    fn spawn(&self, plan: &hz_locate::LaunchPlan) -> std::io::Result<Box<dyn GameProcess>> {
        lock(&self.started).push(plan.exe.clone());
        lock(&self.args).push(plan.args.clone());
        if let Some(request) = Self::request(plan) {
            std::fs::write(request["events"].as_str().unwrap(), &lock(&self.core).1)?;
            lock(&self.requests).push(request);
        }
        let crash = lock(&self.crash_when_exists).as_ref().is_some_and(|f| plan.cwd.join(f).exists());
        Ok(Box::new(FakeProc(!crash, lock(&self.plays).clone())))
    }

    fn ask(&self, plan: &hz_locate::LaunchPlan, _: std::time::Duration) -> std::io::Result<Vec<u8>> {
        assert!(plan.args == ["horizon-core", "check"] && Self::request(plan).is_some());
        Ok(lock(&self.core).0.clone().into_bytes())
    }
}

struct Env {
    root: PathBuf,
    game: PathBuf,
    scratch: tempfile::TempDir,
    rec: Arc<Rec>,
    api: Arc<FakeApi>,
    http: Arc<FakeHttp>,
    procs: Arc<Procs>,
    spawner: Arc<FakeSpawner>,
    clock: Arc<FakeClock>,
    b: Arc<Backend>,
}

fn open(root: &std::path::Path, scratch: &std::path::Path, rec: &Arc<Rec>, api: &Arc<FakeApi>, http: &Arc<FakeHttp>, procs: &Arc<Procs>, spawner: &Arc<FakeSpawner>) -> Arc<Backend> {
    open_with_clock(root, scratch, rec, api, http, procs, spawner, Arc::new(FakeClock::new(1_800_000_000)))
}

#[allow(clippy::too_many_arguments)]
fn open_with_clock(root: &std::path::Path, scratch: &std::path::Path, rec: &Arc<Rec>, api: &Arc<FakeApi>, http: &Arc<FakeHttp>, procs: &Arc<Procs>, spawner: &Arc<FakeSpawner>, clock: Arc<FakeClock>) -> Arc<Backend> {
    let deps = Deps {
        notifier: rec.clone(),
        api: api.clone(),
        http: http.clone(),
        clock,
        procs: procs.clone(),
        probe: Arc::new(DiskProbe(scratch.join("pd"))),
        spawner: spawner.clone(),
        verifier: Verifier::embedded().unwrap(),
        index_verifier: hz_index::IndexVerifier::new(&[("test-index", ed25519_dalek::SigningKey::from_bytes(&TEST_INDEX_SEED).verifying_key().to_bytes())]).unwrap(),
        keys: Arc::new(super::keyring::NoKeyStore), // never the real one of whoever runs the tests
    };
    let b = Backend::open(root, deps).unwrap();
    // the fakes answer on the local development address, not the production default
    b.set_kv("gateway.url", "http://localhost:8787/v1").unwrap();
    b
}

impl Env {
    fn new() -> Self {
        let scratch = tempfile::tempdir().unwrap();
        let (root, game) = (scratch.path().join("data"), scratch.path().join("game"));
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("Game.exe"), b"exe").unwrap();
        std::fs::write(game.join("original.dat"), b"stock").unwrap();
        let manifests = scratch.path().join("pd/Epic/EpicGamesLauncher/Data/Manifests");
        std::fs::create_dir_all(&manifests).unwrap();
        let item = json!({"AppName": "PLACEHOLDER", "InstallLocation": game.display().to_string()});
        std::fs::write(manifests.join("a.item"), item.to_string()).unwrap();
        let (rec, api, http, procs) = (Arc::new(Rec::default()), Arc::new(FakeApi::default()), Arc::new(FakeHttp::default()), Arc::new(Procs::default()));
        let spawner = Arc::new(FakeSpawner { cannot_start: std::sync::atomic::AtomicBool::new(false), crash_when_exists: Mutex::new(None), started: Mutex::default(), args: Mutex::default(), plays: Mutex::default(), core: Mutex::default(), requests: Mutex::default() });
        let clock = Arc::new(FakeClock::new(1_800_000_000));
        let b = open_with_clock(&root, scratch.path(), &rec, &api, &http, &procs, &spawner, clock.clone());
        b.rescan().unwrap();
        Self { root, game, scratch, rec, api, http, procs, spawner, clock, b }
    }

    fn pack(&self, p: PackFolder, file: &str) -> PathBuf {
        let out = self.scratch.path().join("packs").join(file);
        p.build_hzpack(&out);
        out
    }

    /// Installs a pack that writes `horizon/<name>` and switches it on.
    fn mod_on(&self, ident: &str, rev: &str, name: &str) {
        let p = PackFolder::new(ident, rev).file("f.bin", ident.as_bytes()).place("f.bin", Some(&format!("game:/horizon/{name}")));
        self.b.library_install_from_file(self.pack(p, &format!("{}-{rev}.hzpack", ident.replace('/', "_"))).to_str().unwrap()).unwrap();
        self.b.library_set_enabled(ident, true).unwrap();
    }

    fn snapshot(&self) -> BTreeMap<String, Vec<u8>> {
        snapshot(&self.game)
    }

    fn events(&self, name: &str) -> Vec<Value> {
        lock(&self.rec.0).iter().filter(|(n, _)| n == name).map(|(_, v)| v.clone()).collect()
    }
}

fn snapshot(game: &std::path::Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(root: &std::path::Path, dir: &std::path::Path, out: &mut BTreeMap<String, Vec<u8>>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            let rel = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            if p.is_dir() {
                out.insert(format!("{rel}/"), vec![]);
                walk(root, &p, out);
            } else {
                out.insert(rel, std::fs::read(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(game, game, &mut out);
    out
}

fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
    for _ in 0..500 {
        if cond() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("timed out waiting for {what}");
}

fn wait_idle(b: &Backend) {
    wait_until("the game to exit", || !matches!(b.launch_state().phase, LaunchPhase::Running | LaunchPhase::Applying | LaunchPhase::Starting | LaunchPhase::Verifying));
}

#[test]
fn finds_the_game_and_reports_status() {
    let e = Env::new();
    let s = e.b.game_status();
    assert_eq!(s.installs.len(), 1);
    assert_eq!(s.installs[0].store, "epic");
    assert_eq!(s.active_id.as_deref(), Some(s.installs[0].id.as_str()));
    assert_eq!(s.atlas, AtlasState::UnknownBuild);
    assert!(!s.running && !s.drift);
    assert!(!e.events("game").is_empty(), "rescan tells the UI");
    *lock(&e.procs.0) = vec!["Game.exe".into()];
    assert!(e.b.game_status().running);
}

#[test]
fn modded_launch_applies_and_stock_launch_restores_byte_exact() {
    let e = Env::new();
    let stock = e.snapshot();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    assert_eq!(std::fs::read(e.game.join("horizon/a.cfg")).unwrap(), b"ann/one");
    assert_eq!(lock(&e.spawner.started).len(), 1);
    let phases: Vec<String> = e.events("launch").iter().filter_map(|v| v["phase"].as_str().map(str::to_owned)).collect();
    assert!(phases.iter().any(|p| p == "applying") && phases.iter().any(|p| p == "running"), "{phases:?}");

    e.b.launch(LaunchMode::Stock).unwrap();
    wait_idle(&e.b);
    assert_eq!(e.snapshot(), stock);
}

/// Needs Windows Defender running: cargo test -- --ignored
#[test]
fn a_files_sha256_is_computed_for_any_file_and_a_folder_is_refused() {
    let e = Env::new();
    let f = e.scratch.path().join("download.zip");
    std::fs::write(&f, b"abc").unwrap();
    let h = e.b.file_hash(f.to_str().unwrap()).unwrap();
    assert_eq!((h.sha256.as_str(), h.size), ("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad", 3));
    assert!(e.b.file_hash(e.scratch.path().to_str().unwrap()).is_err());
    assert!(e.b.file_hash(e.scratch.path().join("nope").to_str().unwrap()).is_err());
}

#[test]
#[cfg(windows)] // the loader is only built for Windows games
fn a_plugin_launch_carries_the_plugin_loader_and_stock_launch_takes_it_away() {
    let e = Env::new();
    let stock = e.snapshot();
    e.mod_on("ann/cfg-only", "1.0.0", "a.cfg");
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    assert!(!e.game.join("xinput1_4.dll").exists(), "no plugin is switched on, so the game is left alone");
    e.b.library_set_enabled("ann/cfg-only", false).unwrap();
    let plug = PackFolder::new("ann/plug", "1.0.0").file("p.dll", b"MZ").place("p.dll", Some("game:/horizon/plugins/ann/plug/p.dll")).plugin("p.dll");
    e.b.library_install_from_file(e.pack(plug, "plug.hzpack").to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/plug", true).unwrap();
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    assert!(e.game.join("xinput1_4.dll").is_file() && e.game.join("horizon/plugins/ann/plug/p.dll").is_file());
    assert!(std::fs::read_to_string(e.game.join("horizon/plugins.list")).unwrap().ends_with("\nhorizon/plugins/ann/plug/p.dll"));
    e.b.launch(LaunchMode::Stock).unwrap();
    wait_idle(&e.b);
    assert_eq!(e.snapshot(), stock);
    // somebody else's xinput1_4.dll is never overwritten
    std::fs::write(e.game.join("xinput1_4.dll"), b"theirs").unwrap();
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    assert_eq!(std::fs::read(e.game.join("xinput1_4.dll")).unwrap(), b"theirs");
}

#[test]
#[cfg(windows)]
fn a_loader_placed_by_an_older_version_is_still_ours_after_an_update() {
    let e = Env::new();
    let bin = e.scratch.path().join("larp").join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("launch.ps1"), b"# go").unwrap();
    let shell = e.scratch.path().join("powershell.exe");
    std::fs::write(&shell, b"x").unwrap();
    let plug = PackFolder::new("ann/plug", "1.0.0").file("p.dll", b"MZ").place("p.dll", Some("game:/horizon/plugins/ann/plug/p.dll")).plugin("p.dll");
    e.b.library_install_from_file(e.pack(plug, "plug.hzpack").to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/plug", true).unwrap();
    for (folder, port) in [(e.game.clone(), false), (bin.clone(), true)] {
        if port {
            // a registered port: the proxy never goes beside a launcher picked by hand
            let args = format!("-NoProfile -File \"{}\"", bin.join("launch.ps1").display());
            e.b.register_port(super::port_store::InstalledPort { id: "larp".into(), name: "larp".into(), url: String::new(), exe: shell.display().to_string(), args, standalone: true, folder: String::new(), home: String::new(), own_folder: true }).unwrap();
        }
        e.b.launch(LaunchMode::Modded).unwrap();
        wait_idle(&e.b);
        let current = std::fs::read(folder.join("xinput1_4.dll")).unwrap();
        // as if the previous version of HorizonMods had put a different loader there
        std::fs::write(folder.join("xinput1_4.dll"), b"older loader").unwrap();
        let mut placed: Vec<String> = e.b.kv_json("plugins.placed").unwrap_or_default();
        assert!(placed.contains(&hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&current))), "what we place is remembered");
        placed.push(hex::encode(<sha2::Sha256 as sha2::Digest>::digest(b"older loader")));
        e.b.set_kv_json("plugins.placed", &placed).unwrap();
        e.b.launch(LaunchMode::Modded).unwrap();
        wait_idle(&e.b);
        assert_eq!(std::fs::read(folder.join("xinput1_4.dll")).unwrap(), current, "port folder: {port}");
    }
}

#[test]
#[cfg(windows)]
fn a_port_that_runs_from_its_own_folder_gets_the_proxy_there_and_stock_launch_takes_it_away() {
    let e = Env::new();
    let bin = e.scratch.path().join("larp").join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("larp.exe"), b"x").unwrap();
    std::fs::write(bin.join("launch.ps1"), b"# go").unwrap();
    let shell = e.scratch.path().join("powershell.exe");
    std::fs::write(&shell, b"x").unwrap();
    // a registered port (here one in a folder the person owns), not a launcher picked by hand
    let args = format!("-NoProfile -File \"{}\"", bin.join("launch.ps1").display());
    e.b.register_port(super::port_store::InstalledPort { id: "larp".into(), name: "larp".into(), url: String::new(), exe: shell.display().to_string(), args, standalone: true, folder: String::new(), home: String::new(), own_folder: true }).unwrap();
    let plug = PackFolder::new("ann/plug", "1.0.0").file("p.dll", b"MZ").place("p.dll", Some("game:/horizon/plugins/ann/plug/p.dll")).plugin("p.dll");
    e.b.library_install_from_file(e.pack(plug, "plug.hzpack").to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/plug", true).unwrap();
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    assert!(bin.join("xinput1_4.dll").is_file(), "the proxy sits beside the port's exe");
    assert!(!e.game.join("xinput1_4.dll").exists(), "and not in the game folder");
    let list = std::fs::read_to_string(bin.join("horizon/plugins.list")).unwrap();
    assert!(list.starts_with(&format!("base={}", e.game.display())) && list.ends_with("\nhorizon/plugins/ann/plug/p.dll"), "{list}");
    e.b.launch(LaunchMode::Stock).unwrap();
    wait_idle(&e.b);
    assert!(!bin.join("xinput1_4.dll").exists() && !bin.join("horizon/plugins.list").exists());
    // somebody else's xinput1_4.dll (another mod loader) is left alone
    std::fs::write(bin.join("xinput1_4.dll"), b"theirs").unwrap();
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    assert_eq!(std::fs::read(bin.join("xinput1_4.dll")).unwrap(), b"theirs");
}

#[test]
#[cfg(windows)]
fn the_proxy_never_goes_beside_a_launcher_the_person_chose_and_plugin_mods_then_say_why() {
    let e = Env::new();
    let own = e.scratch.path().join("tools");
    std::fs::create_dir_all(&own).unwrap();
    let tool = own.join("my-launcher.exe");
    std::fs::write(&tool, b"x").unwrap();
    e.b.launcher_set(tool.to_str().unwrap(), "", true).unwrap();
    let plug = PackFolder::new("ann/plug", "1.0.0").file("p.dll", b"MZ").place("p.dll", Some("game:/horizon/plugins/ann/plug/p.dll")).plugin("p.dll");
    e.b.library_install_from_file(e.pack(plug, "plug.hzpack").to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/plug", true).unwrap();
    // refused before anything is placed, like the other launches that cannot start
    let err = e.b.launch(LaunchMode::Modded).unwrap_err();
    let message = crate::error::user_message(&err);
    assert!(message.contains("my-launcher.exe") && message.contains("Game ports"), "{message}");
    assert!(!own.join("xinput1_4.dll").exists() && !own.join("horizon").exists(), "nothing of ours beside their launcher");
}

#[test]
fn a_fork_of_the_cnf_port_with_its_own_launcher_gets_the_plugins_beside_its_engine() {
    let e = Env::new();
    let fork = e.scratch.path().join("some-fork");
    let bin = fork.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(fork.join("SomeFork.exe"), b"x").unwrap();
    std::fs::write(bin.join("larp.exe"), b"engine").unwrap();
    e.b.launcher_set(fork.join("SomeFork.exe").to_str().unwrap(), "--play", true).unwrap();
    assert_eq!(e.b.active_port().as_deref(), Some("larp"), "a mod made for larp fits its forks");
    let plug = PackFolder::new("ann/plug", "1.0.0").file("p.dll", b"MZ").place("p.dll", Some("game:/horizon/plugins/ann/plug/p.dll")).plugin("p.dll");
    e.b.library_install_from_file(e.pack(plug, "plug.hzpack").to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/plug", true).unwrap();
    // the engine is the game: nothing is changed under it
    *lock(&e.procs.0) = vec!["larp.exe".into()];
    assert!(e.b.is_game_running() && e.b.launch(LaunchMode::Modded).is_err());
    lock(&e.procs.0).clear();

    let list = bin.join("horizon/plugins.list");
    #[cfg(windows)]
    {
        e.b.launch(LaunchMode::Modded).unwrap();
        wait_idle(&e.b);
        assert!(bin.join("xinput1_4.dll").is_file() && list.is_file());
        assert!(!fork.join("xinput1_4.dll").exists() && !fork.join("horizon").exists(), "nothing beside the fork's own launcher");
    }
    // its launcher stays open while the game runs, so once it closes nothing is waited for
    *lock(&e.spawner.plays) = Some((e.procs.clone(), "larp.exe".into()));
    lock(&e.rec.0).clear();
    e.b.launch(LaunchMode::Stock).unwrap();
    wait_idle(&e.b);
    *lock(&e.spawner.plays) = None;
    assert!(!lock(&e.rec.0).iter().any(|(_, p)| p.to_string().contains("Waiting for the game")));
    assert!(!list.exists());
}

/// A package of a core that is on no list, as a folder.
fn core_package(e: &Env, start: &str) -> PathBuf {
    let dir = e.scratch.path().join("other-core");
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    std::fs::write(dir.join("bin/other.exe"), b"engine").unwrap();
    std::fs::write(dir.join("Own.exe"), b"launcher").unwrap();
    let manifest = format!(r#"{{"api":1,"id":"other-core","name":"Other core","version":"2.1","engine":"bin/other.exe","features":["plugins"]{start}}}"#);
    std::fs::write(dir.join("horizon-core.json"), manifest).unwrap();
    dir
}

#[test]
fn any_core_that_speaks_the_api_is_added_checked_and_given_the_plugins_in_a_request() {
    let e = Env::new();
    let dir = core_package(&e, "");
    let done = e.b.ports_use_folder("", dir.to_str().unwrap()).unwrap();
    assert_eq!((done.name.as_str(), done.tag.as_str(), done.note.as_str()), ("Other core", "2.1", ""));
    assert_eq!(done.launcher.args, "horizon-core run");
    assert_eq!(e.b.active_port().as_deref(), Some("other-core"));
    assert!(!dir.join("data").exists(), "where it keeps its saves is its own affair");
    *lock(&e.procs.0) = vec!["other.exe".into()];
    assert!(e.b.is_game_running(), "its engine is the game");
    lock(&e.procs.0).clear();

    let plug = PackFolder::new("ann/plug", "1.0.0").file("p.dll", b"MZ").place("p.dll", Some("game:/horizon/plugins/ann/plug/p.dll")).plugin("p.dll");
    e.b.library_install_from_file(e.pack(plug, "plug.hzpack").to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/plug", true).unwrap();
    let placed = e.game.join("horizon").join("plugins").join("ann").join("plug").join("p.dll");

    // a core that cannot run the game here says why, before anything in the game folder changes
    *lock(&e.spawner.core) = (r#"{"api":1,"ok":false,"problems":["No such card."]}"#.into(), String::new());
    let err = crate::error::user_message(&e.b.launch(LaunchMode::Modded).unwrap_err());
    assert!(err.contains("Other core") && err.contains("No such card."), "{err}");
    assert!(!placed.exists() && lock(&e.spawner.started).is_empty());

    let events = "{\"event\":\"plugin\",\"mod\":\"ann/plug\",\"ok\":false,\"error\":\"bad image\"}\n{\"event\":\"started\",\"game\":\"/elsewhere/game.exe\"}\n";
    *lock(&e.spawner.core) = (r#"{"api":1,"ok":true,"problems":[]}"#.into(), events.into());
    *lock(&e.spawner.plays) = Some((e.procs.clone(), "other.exe".into()));
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    let request = lock(&e.spawner.requests).last().cloned().unwrap();
    assert_eq!(request["plugins"], serde_json::json!([{ "mod": "ann/plug", "file": placed }]));
    assert_eq!(request["game"]["dir"], serde_json::json!(e.game));
    assert!(placed.is_file() && !dir.join("bin/xinput1_4.dll").exists() && !e.game.join("xinput1_4.dll").exists(), "nothing but the mods is put anywhere");
    let told = e.b.notices_unread().unwrap().into_iter().map(|n| n.body).collect::<String>();
    assert!(told.contains("bad image") && told.contains("/elsewhere/game.exe"), "{told}");

    e.b.launch(LaunchMode::Stock).unwrap();
    wait_idle(&e.b);
    assert_eq!(lock(&e.spawner.requests).last().unwrap()["plugins"], serde_json::json!([]));
    assert!(!placed.exists());
}

#[test]
fn a_core_that_cannot_start_the_game_says_why_and_its_own_launcher_is_used_when_it_has_one() {
    let e = Env::new();
    let dir = core_package(&e, r#","family":"larp","start":{"program":"Own.exe","args":["--play"]}"#);
    let done = e.b.ports_use_folder("ignored", dir.to_str().unwrap()).unwrap();
    assert!(done.launcher.exe.ends_with("Own.exe") && done.launcher.args == "--play" && !done.note.is_empty());
    assert_eq!(e.b.active_port().as_deref(), Some("larp"), "a mod made for larp fits it");
    *lock(&e.spawner.core) = (r#"{"api":1,"ok":true}"#.into(), "{\"event\":\"error\",\"message\":\"No memory left.\"}\n".into());
    e.b.launch(LaunchMode::Stock).unwrap();
    wait_idle(&e.b);
    let state = e.b.launch_state();
    assert!(state.message.contains("Other core could not start the game. No memory left."), "{}", state.message);
}

#[test]
fn a_core_of_another_api_version_stops_the_launch_and_says_what_to_update() {
    let e = Env::new();
    let dir = core_package(&e, "");
    e.b.ports_use_folder("", dir.to_str().unwrap()).unwrap();
    let file = dir.join("horizon-core.json");
    let ours = std::fs::read_to_string(&file).unwrap();
    for (api, what) in [("2", "Update HorizonMods"), ("0", "Get a newer version of the core")] {
        std::fs::write(&file, ours.replace(r#""api":1"#, &format!(r#""api":{api}"#))).unwrap();
        for mode in [LaunchMode::Stock, LaunchMode::Modded] {
            let err = crate::error::user_message(&e.b.launch(mode).unwrap_err());
            assert!(err.contains(what), "{err}");
            assert!(e.b.launch_state().message.contains(what));
        }
    }
    assert!(lock(&e.spawner.started).is_empty(), "the engine is not started without its request");
}

#[test]
fn a_plugin_that_ends_the_game_while_it_loads_is_named() {
    // started by the launcher itself, and through the core's own launcher; the game is seen running or gone too fast for that
    for (start, seen) in [("", true), ("", false), (r#","start":{"program":"Own.exe"}"#, true), (r#","start":{"program":"Own.exe"}"#, false)] {
        let e = Env::new();
        e.b.ports_use_folder("", core_package(&e, start).to_str().unwrap()).unwrap();
        for id in ["ann/fine", "ann/boom"] {
            let plug = PackFolder::new(id, "1.0.0").file("p.dll", b"MZ").place("p.dll", Some(&format!("game:/horizon/plugins/{id}/p.dll"))).plugin("p.dll");
            e.b.library_install_from_file(e.pack(plug, "plug.hzpack").to_str().unwrap()).unwrap();
            e.b.library_set_enabled(id, true).unwrap();
        }
        let fine = "{\"event\":\"loading\",\"mod\":\"ann/fine\"}\n{\"event\":\"plugin\",\"mod\":\"ann/fine\",\"ok\":true}\n{\"event\":\"loading\",\"mod\":\"ann/boom\"}\n";
        *lock(&e.spawner.core) = (r#"{"api":1,"ok":true}"#.into(), fine.into());
        *lock(&e.spawner.crash_when_exists) = Some(".".into());
        *lock(&e.spawner.plays) = seen.then(|| (e.procs.clone(), "other.exe".into()));
        for mode in [LaunchMode::Modded, LaunchMode::Safe] {
            e.b.launch(mode).unwrap();
            wait_idle(&e.b);
            let state = e.b.launch_state();
            assert!(matches!(state.phase, LaunchPhase::Failed) && state.message.contains("ann/boom") && !state.message.contains("ann/fine"), "{start} {seen} {state:?}");
        }
        let told = e.b.notices_unread().unwrap().into_iter().map(|n| n.body).collect::<String>();
        assert!(told.contains("ann/boom"), "{told}");
    }
}

/// A core's .zip with its program and one more file.
fn core_zip(e: &Env, version: &str, extra: &str) -> String {
    let manifest = format!(r#"{{"api":1,"id":"zip-core","name":"Zip core","version":"{version}","engine":"z.exe"}}"#);
    let path = e.scratch.path().join(format!("{version}.zip"));
    std::fs::write(&path, zip_of(&[("Zip/horizon-core.json", manifest.as_bytes()), ("Zip/z.exe", b"x"), (extra, b"s")])).unwrap();
    path.display().to_string()
}

/// A core installed from a .zip, with saves and settings it wrote since.
fn played_core(e: &Env) -> std::path::PathBuf {
    e.b.ports_use_folder("", &core_zip(e, "1", "Zip/options.ini")).unwrap();
    let live = e.root.join("ports/zip-core/current");
    for (rel, text) in [("data/slot1", "chapter 3"), ("saves/deep/slot2.sav", "chapter 4"), ("options.ini", "mine"), ("bin/dlss/nvngx.dll", "fetched")] {
        std::fs::create_dir_all(live.join(rel).parent().unwrap()).unwrap();
        std::fs::write(live.join(rel), text).unwrap();
    }
    live
}

fn assert_played(live: &std::path::Path) {
    let read = |rel: &str| std::fs::read_to_string(live.join(rel)).unwrap_or_default();
    assert_eq!([read("data/slot1"), read("saves/deep/slot2.sav"), read("options.ini"), read("bin/dlss/nvngx.dll")], ["chapter 3", "chapter 4", "mine", "fetched"]);
}

#[cfg(windows)]
#[test]
fn an_update_of_a_core_that_is_in_use_changes_nothing_and_works_once_it_is_closed() {
    use std::os::windows::fs::OpenOptionsExt;
    let e = Env::new();
    let live = played_core(&e);
    let running = std::fs::OpenOptions::new().read(true).share_mode(1).open(live.join("z.exe")).unwrap();
    for _ in 0..2 {
        assert!(e.b.ports_use_folder("", &core_zip(&e, "2", "Zip/options.ini")).is_err());
        assert_played(&live);
        assert!(std::fs::read_to_string(live.join("horizon-core.json")).unwrap().contains(r#""version":"1""#));
    }
    drop(running);
    assert_eq!(e.b.ports_use_folder("", &core_zip(&e, "2", "Zip/options.ini")).unwrap().tag, "2");
    assert_played(&live);
}

#[test]
fn a_second_install_waits_for_the_first_so_no_saves_are_lost() {
    let e = Env::new();
    let live = played_core(&e);
    let update = core_zip(&e, "2", "Zip/new.txt");
    let id = e.b.ports_installed()[0].id.clone();
    let first = e.b.ports.lock().unwrap(); // an install under way
    let refused = |err: hz_kernel::AppError| crate::error::user_message(&err).contains("Another port is being installed");
    assert!(refused(e.b.ports_use_folder("", &update).unwrap_err()));
    assert!(refused(e.b.ports_install("Ann Port", "https://github.com/ann/port", false).unwrap_err()));
    assert!(refused(e.b.ports_uninstall(&id, false).unwrap_err()));
    assert_played(&live);
    drop(first);
    // both at the same moment, many times: one of them may be refused, nothing is lost
    for _ in 0..15 {
        std::thread::scope(|s| {
            for _ in 0..2 {
                s.spawn(|| e.b.ports_use_folder("", &update));
            }
        });
        assert_played(&live);
    }
}

#[test]
fn an_update_of_a_core_that_was_cut_off_loses_nothing() {
    let e = Env::new();
    let live = played_core(&e);
    // the power went between setting the old copy aside and putting the new one in its place
    std::fs::rename(&live, live.with_file_name("previous.part")).unwrap();
    assert_eq!(e.b.ports_use_folder("", &core_zip(&e, "2", "Zip/new.txt")).unwrap().tag, "2");
    assert_played(&live);
    assert!(live.join("new.txt").is_file() && !live.with_file_name("previous.part").exists());
}

#[test]
fn an_update_keeps_the_saves_set_aside_when_the_port_began_to_share_them() {
    let e = Env::new();
    let live = played_core(&e);
    std::fs::create_dir_all(live.join("data.hz-before-7")).unwrap();
    std::fs::write(live.join("data.hz-before-7/slot"), "older game").unwrap();
    // installed before there was a list of shipped files
    std::fs::remove_file(e.root.join("ports/zip-core/shipped.json")).unwrap();
    e.b.ports_use_folder("", &core_zip(&e, "2", "Zip/new.txt")).unwrap();
    assert_played(&live);
    assert_eq!(std::fs::read(live.join("data.hz-before-7/slot")).unwrap(), b"older game");
}

#[test]
fn a_core_from_a_zip_gets_a_folder_of_its_own_and_an_update_drops_only_what_the_old_one_shipped() {
    let e = Env::new();
    e.b.ports_use_folder("", &core_zip(&e, "1", "Zip/shaders/old.dxil")).unwrap();
    let live = e.root.join("ports/zip-core/current");
    std::fs::write(live.join("progress.dat"), b"mine").unwrap();
    let done = e.b.ports_use_folder("", &core_zip(&e, "2", "Zip/shaders/new.dxil")).unwrap();
    assert_eq!(done.tag, "2");
    assert!(live.join("shaders/new.dxil").is_file() && !live.join("shaders/old.dxil").exists());
    assert_eq!(std::fs::read(live.join("progress.dat")).unwrap(), b"mine");
    assert_eq!(e.b.ports_installed().len(), 1);
    // a package that is none leaves everything as it is
    let bad = e.scratch.path().join("bad.zip");
    std::fs::write(&bad, zip_of(&[("a.txt", b"x")])).unwrap();
    assert!(e.b.ports_use_folder("", bad.to_str().unwrap()).is_err() && live.join("z.exe").is_file());
}

#[test]
fn a_mod_loader_starts_the_game_with_the_game_exe_last_and_safe_launch_never_blames_it() {
    let e = Env::new();
    let loader = PackFolder::new("ann/loader", "1.0.0").file("ld.exe", b"loader").place("ld.exe", Some("game:/horizon/loader/")).loader("ld.exe", &["--quiet"]);
    e.b.library_install_from_file(e.pack(loader, "ann_loader-1.0.0.hzpack").to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/loader", true).unwrap();
    e.mod_on("ann/one", "1.0.0", "a.cfg");

    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    let exe = lock(&e.spawner.started).last().cloned().unwrap();
    assert_eq!(exe, e.game.join("horizon/loader/ld.exe"));
    let args = lock(&e.spawner.args).last().cloned().unwrap();
    assert_eq!(args[0], "--quiet");
    assert!(args.last().unwrap().ends_with(".exe") && args.len() == 2, "{args:?}");

    // Safe launch tests only the other mod; the loader is applied every round
    e.b.launch(LaunchMode::Safe).unwrap();
    wait_idle(&e.b);
    assert!(e.game.join("horizon/loader/ld.exe").exists());
    assert_eq!(lock(&e.spawner.started).last().cloned().unwrap(), e.game.join("horizon/loader/ld.exe"));

    // two loaders: refused with both names
    let second = PackFolder::new("bob/other-loader", "1.0.0").file("o.exe", b"x").place("o.exe", Some("game:/horizon/o.exe")).loader("o.exe", &[]);
    e.b.library_install_from_file(e.pack(second, "bob_other-1.0.0.hzpack").to_str().unwrap()).unwrap();
    e.b.library_set_enabled("bob/other-loader", true).unwrap();
    let err = e.b.launch(LaunchMode::Modded).unwrap_err();
    assert!(crate::error::user_message(&err).contains("only one can start the game"), "{}", crate::error::user_message(&err));
}

#[test]
fn a_standalone_launcher_gets_no_game_file_and_an_old_one_inside_an_installed_port_counts_as_standalone() {
    let e = Env::new();
    let tool = e.scratch.path().join("port-launcher.exe");
    std::fs::write(&tool, b"x").unwrap();
    e.b.launcher_set(tool.to_str().unwrap(), "--fast", true).unwrap();
    e.b.launch(LaunchMode::Stock).unwrap();
    wait_idle(&e.b);
    assert_eq!(lock(&e.spawner.args).last().cloned().unwrap(), ["--fast"]);

    // saved by an earlier version (no standalone field), inside a port HorizonMods installed
    let inside = e.root.join("ports/ann__port/v1");
    std::fs::create_dir_all(&inside).unwrap();
    std::fs::write(inside.join("p.exe"), b"x").unwrap();
    e.b.set_kv_json("launcher", &serde_json::json!({"exe": inside.join("p.exe").display().to_string(), "args": ""})).unwrap();
    assert!(e.b.launcher_get().standalone);
    e.b.set_kv_json("launcher", &serde_json::json!({"exe": tool.display().to_string(), "args": ""})).unwrap();
    assert!(!e.b.launcher_get().standalone, "a launcher the person chose keeps getting the game file");
}

#[test]
fn a_chosen_launcher_starts_every_launch_stock_included_and_excludes_a_mod_loader() {
    let e = Env::new();
    let tool = e.scratch.path().join("runtime.exe");
    std::fs::write(&tool, b"x").unwrap();
    assert!(e.b.launcher_set("relative.exe", "", false).is_err());
    assert!(e.b.launcher_set(e.scratch.path().join("missing.exe").to_str().unwrap(), "", false).is_err());
    e.b.launcher_set(tool.to_str().unwrap(), "launch --res \"a b\"", false).unwrap();

    e.b.launch(LaunchMode::Stock).unwrap();
    wait_idle(&e.b);
    assert_eq!(lock(&e.spawner.started).last().cloned().unwrap(), tool);
    let args = lock(&e.spawner.args).last().cloned().unwrap();
    assert_eq!(&args[..3], ["launch", "--res", "a b"]);
    assert!(args.last().unwrap().ends_with(".exe") && args.len() == 4, "{args:?}");

    // a launcher and a mod loader both want to start the game: refused before anything is applied
    let loader = PackFolder::new("ann/loader", "1.0.0").file("ld.exe", b"l").place("ld.exe", Some("game:/horizon/ld.exe")).loader("ld.exe", &[]);
    e.b.library_install_from_file(e.pack(loader, "ann_loader-1.0.0.hzpack").to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/loader", true).unwrap();
    let err = e.b.launch(LaunchMode::Modded).unwrap_err();
    assert!(crate::error::user_message(&err).contains("Use one"));
    assert!(!e.game.join("horizon").exists());

    // removing it goes back to starting the game directly
    e.b.launcher_set("", "", false).unwrap();
    e.b.launch(LaunchMode::Stock).unwrap();
    wait_idle(&e.b);
    assert_eq!(lock(&e.spawner.started).last().cloned().unwrap(), e.game.join("Game.exe"));
}

#[test]
fn a_followed_port_is_reported_once_its_repository_has_a_newer_commit_until_marked_updated() {
    let e = Env::new();
    let url = "https://github.com/ann/port";
    e.b.set_kv("ports.installed", &json!([{"id": "ann-port", "name": "Ann Port", "url": url, "exe": "x.exe", "args": "", "standalone": true, "folder": "", "home": "", "ownFolder": true}]).to_string()).unwrap();
    assert!(e.b.ports_follow("Ann Port", "https://evil.example/ann/port").is_err());
    e.api.on("api.github.com/repos/ann/port/commits", Ok(r#"[{"sha":"aaa111"}]"#.into()));
    e.b.ports_follow("Ann Port", url).unwrap();
    assert!(e.b.ports_check().is_empty());

    e.api.on("api.github.com/repos/ann/port/commits", Ok(r#"[{"sha":"bbb222"}]"#.into()));
    let up = e.b.ports_check();
    assert_eq!(up, [super::ports::PortUpdate { name: "Ann Port".into(), url: url.into(), installable: true }]);
    assert_eq!(e.b.ports_check().len(), 1, "asking again does not forget it");

    e.b.ports_mark_updated(url).unwrap();
    assert!(e.b.ports_check().is_empty());

    // an unreachable host is skipped, not reported
    e.api.on("api.github.com/repos/ann/port/commits", Err(crate::error::offline("down")));
    assert!(e.b.ports_check().is_empty());
    e.b.ports_unfollow(url).unwrap();
    assert!(e.b.ports_followed().is_empty());
}

#[test]
fn signing_out_ends_this_sign_in_on_the_server_too_and_works_without_it() {
    let e = Env::new();
    sign_in_as(&e, "ann");
    e.api.on("me/sign-out", Err(offline("down")));
    lock(&e.api.seen).clear();
    assert!(matches!(e.b.account_sign_out().unwrap(), super::dto::Account::Guest));
    let told = || lock(&e.api.seen).iter().filter(|s| s.starts_with("POST ") && s.ends_with("/me/sign-out")).count();
    for _ in 0..200 {
        if told() > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(told(), 1);
    // a guest has nothing to end
    e.b.account_sign_out().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert_eq!(told(), 1);
}

/// A fake GitHub with one release of repository ann/port holding `assets` (name, bytes, digest); returns the repository address.
fn fake_release(e: &Env, assets: &[(&str, Vec<u8>, Option<String>)]) -> String {
    let list: Vec<String> = assets
        .iter()
        .map(|(n, b, d)| {
            let digest = d.as_ref().map_or(String::new(), |h| format!(r#","digest":"sha256:{h}""#));
            format!(r#"{{"name":"{n}","size":{},"browser_download_url":"https://github.com/ann/port/releases/download/v1.2/{n}"{digest}}}"#, b.len())
        })
        .collect();
    e.api.on("api.github.com/repos/ann/port/releases", Ok(format!(r#"[{{"tag_name":"v1.2","draft":false,"assets":[{}]}}]"#, list.join(","))));
    e.api.on("api.github.com/repos/ann/port/commits", Ok(r#"[{"sha":"c0ffee"}]"#.into()));
    for (n, b, _) in assets {
        lock(&e.http.0).insert(format!("https://github.com/ann/port/releases/download/v1.2/{n}"), b.clone());
    }
    "https://github.com/ann/port".into()
}

fn sha(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(bytes))
}

#[test]
fn a_port_exe_installs_from_a_checked_release_becomes_a_standalone_launcher_and_is_followed() {
    let e = Env::new();
    let exe = b"program".to_vec();
    let url = fake_release(&e, &[("Port-Launcher.exe", exe.clone(), Some(sha(&exe))), ("Port-Setup.exe", b"installer".to_vec(), None)]);
    let plan = e.b.ports_plan(&url).unwrap();
    assert!(plan.verified && plan.tag == "v1.2" && plan.asset == "Port-Launcher.exe");
    let done = e.b.ports_install("Ann Port", &url, false).unwrap();
    assert!(std::path::Path::new(&done.launcher.exe).is_file() && done.launcher.exe.ends_with("Port-Launcher.exe"));
    assert!(done.launcher.standalone);
    assert_eq!(e.b.launcher_get(), done.launcher);
    assert_eq!(e.b.ports_followed().len(), 1);
}

#[test]
fn a_download_that_does_not_match_its_checksum_is_thrown_away() {
    let e = Env::new();
    let url = fake_release(&e, &[("port.exe", b"program".to_vec(), Some("0".repeat(64)))]);
    let err = e.b.ports_install("Ann Port", &url, true).unwrap_err();
    assert!(crate::error::user_message(&err).contains("does not match"));
    assert!(e.b.launcher_get().exe.is_empty());
    assert!(!e.root.join("ports/ann__port/download.part").exists());
}

#[test]
fn a_release_without_a_checksum_installs_only_when_the_person_says_so() {
    let e = Env::new();
    let url = fake_release(&e, &[("port.exe", b"program".to_vec(), None)]);
    assert!(!e.b.ports_plan(&url).unwrap().verified);
    assert!(crate::error::user_message(&e.b.ports_install("Ann Port", &url, false).unwrap_err()).contains("no checksum"));
    assert!(e.b.launcher_get().exe.is_empty());
    assert!(e.b.ports_install("Ann Port", &url, true).unwrap().launcher.exe.ends_with("port.exe"));
}

#[test]
fn the_checksum_file_of_the_release_is_used_when_github_shows_none() {
    let e = Env::new();
    let exe = b"program".to_vec();
    let sums = format!("{}  port.exe\n", sha(&exe)).into_bytes();
    let url = fake_release(&e, &[("port.exe", exe, None), ("SHA256SUMS.txt", sums, None)]);
    assert!(e.b.ports_plan(&url).unwrap().verified);
    e.b.ports_install("Ann Port", &url, false).unwrap();
}

fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::Write;
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (n, b) in files {
        w.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
        w.write_all(b).unwrap();
    }
    w.finish().unwrap().into_inner()
}

#[test]
fn a_portable_zip_is_unpacked_and_its_launcher_becomes_the_launcher() {
    let e = Env::new();
    let z = zip_of(&[("Port.exe", b"launcher"), ("Port-cli.exe", b"cli"), ("runtime/a.dll", b"dll"), ("docs/readme.md", b"hi")]);
    let url = fake_release(&e, &[("Port-0.3-windows-x64.zip", z.clone(), Some(sha(&z))), ("PortSetup.exe", b"installer".to_vec(), None)]);
    assert_eq!(e.b.ports_plan(&url).unwrap().asset, "Port-0.3-windows-x64.zip");
    let done = e.b.ports_install("Ann Port", &url, false).unwrap();
    assert!(done.launcher.exe.ends_with("Port.exe") && std::path::Path::new(&done.launcher.exe).is_file());
    assert!(std::path::Path::new(&done.folder).join("runtime/a.dll").is_file());
    assert!(!e.root.join("ports/ann__port/download.part").exists() && !e.root.join("ports/ann__port/unpack.part").exists());
    // installing again over the same release works and leaves one copy
    e.b.ports_install("Ann Port", &url, false).unwrap();
}

#[test]
fn installing_a_port_again_or_updating_it_keeps_what_the_port_and_the_person_wrote() {
    let e = Env::new();
    let z = zip_of(&[("Port.exe", b"launcher"), ("runtime/a.dll", b"dll"), ("settings.ini", b"width=800"), ("data/pak0.bin", b"assets")]);
    let url = fake_release(&e, &[("Port-windows-x64.zip", z.clone(), Some(sha(&z)))]);
    let done = e.b.ports_install("Ann Port", &url, false).unwrap();
    let folder = std::path::PathBuf::from(&done.folder);
    let write = |dir: &std::path::Path, rel: &str, text: &str| {
        std::fs::create_dir_all(dir.join(rel).parent().unwrap()).unwrap();
        std::fs::write(dir.join(rel), text).unwrap();
    };
    let read = |rel: &str| std::fs::read_to_string(folder.join(rel)).unwrap_or_default();
    // the person plays and changes a setting; then the same release is installed again
    write(&folder, "saves/slot1.sav", "chapter 3");
    write(&folder, "settings.ini", "width=2560");
    e.b.ports_install("Ann Port", &url, false).unwrap();
    assert_eq!((read("saves/slot1.sav"), read("settings.ini")), ("chapter 3".into(), "width=2560".into()));
    assert_eq!((read("data/pak0.bin"), read("Port.exe")), ("assets".into(), "launcher".into()));
    // and an older release, with its own files, is replaced by this one
    let old = folder.with_file_name("v1.1");
    std::fs::rename(&folder, &old).unwrap();
    write(&old, "data/pak0.bin", "old assets");
    write(&old, "runtime/gone.dll", "stale");
    write(&old, "shots/1.png", "png");
    e.b.ports_install("Ann Port", &url, false).unwrap();
    assert_eq!((read("saves/slot1.sav"), read("settings.ini"), read("shots/1.png")), ("chapter 3".into(), "width=2560".into(), "png".into()));
    assert_eq!(read("data/pak0.bin"), "assets", "the new release's own files win");
    assert!(!folder.join("runtime/gone.dll").exists(), "old program files do not follow");
    assert!(!old.exists() && !folder.with_file_name("previous.part").exists());
}

#[test]
fn a_port_installs_again_after_an_update_that_was_cut_off_and_loses_no_saves() {
    let e = Env::new();
    let z = zip_of(&[("Port.exe", b"launcher"), ("settings.ini", b"width=800")]);
    let url = fake_release(&e, &[("Port-windows-x64.zip", z.clone(), Some(sha(&z)))]);
    let folder = std::path::PathBuf::from(e.b.ports_install("Ann Port", &url, false).unwrap().folder);
    let left = folder.with_file_name("previous.part");
    for (dir, rel, text) in [(&left, "saves/old.sav", "chapter 1"), (&left, "saves/both.sav", "chapter 2"), (&folder, "saves/both.sav", "chapter 3")] {
        std::fs::create_dir_all(dir.join("saves")).unwrap();
        std::fs::write(dir.join(rel), text).unwrap();
    }
    e.b.ports_install("Ann Port", &url, false).unwrap();
    let read = |p: std::path::PathBuf| std::fs::read_to_string(p).unwrap_or_default();
    assert_eq!((read(folder.join("saves/old.sav")), read(folder.join("saves/both.sav"))), ("chapter 1".into(), "chapter 3".into()));
    // the save both had is not thrown away: the older one stays where it is, and the person is told
    let kept = folder.with_file_name("previous-1.part");
    assert_eq!(read(kept.join("saves/both.sav")), "chapter 2");
    assert!(!left.exists() && e.b.notices_unread().unwrap().iter().any(|n| n.body.contains("previous-1.part")));
    e.b.ports_install("Ann Port", &url, false).unwrap();
    assert_eq!(read(folder.join("saves/both.sav")), "chapter 3");
}

#[test]
fn a_checksum_of_another_file_of_the_release_is_not_taken_for_the_ports() {
    let e = Env::new();
    let tool = b"tool".to_vec();
    let url = fake_release(&e, &[("port-launcher.exe", b"program".to_vec(), None), ("tool.exe", tool.clone(), None), ("tool.exe.sha256", sha(&tool).into_bytes(), None)]);
    assert!(!e.b.ports_plan(&url).unwrap().verified);
    e.b.ports_install("Ann Port", &url, true).unwrap();
}

#[test]
fn a_release_whose_tag_changed_only_in_letter_case_does_not_take_the_port_with_it() {
    let e = Env::new();
    let exe = b"program".to_vec();
    let url = fake_release(&e, &[("port.exe", exe.clone(), Some(sha(&exe)))]);
    let folder = std::path::PathBuf::from(e.b.ports_install("Ann Port", &url, false).unwrap().folder);
    std::fs::write(folder.join("slot1.sav"), "chapter 3").unwrap();
    // the folder of the release before it, as Windows has it when the new tag is "v1.2" and the old one was "V1.2"
    std::fs::rename(&folder, folder.with_file_name("x")).unwrap();
    std::fs::rename(folder.with_file_name("x"), folder.with_file_name("V1.2")).unwrap();
    let done = e.b.ports_install("Ann Port", &url, false).unwrap();
    assert!(std::path::Path::new(&done.launcher.exe).is_file());
    let kept = |d: &str| std::fs::read_to_string(folder.with_file_name(d).join("slot1.sav")).is_ok_and(|s| s == "chapter 3");
    assert!(kept("v1.2") || kept("V1.2"));
}

#[test]
fn uninstalling_a_port_keeps_what_was_written_in_it_and_removes_what_it_shipped() {
    // with the list of shipped files, and for a port installed before there was one
    for listed in [true, false] {
        let e = Env::new();
        let z = zip_of(&[("Port.exe", b"launcher"), ("settings.ini", b"width=800"), ("data/pak0.bin", b"assets")]);
        let url = fake_release(&e, &[("Port-windows-x64.zip", z.clone(), Some(sha(&z)))]);
        let done = e.b.ports_install("Ann Port", &url, false).unwrap();
        let folder = std::path::PathBuf::from(&done.folder);
        std::fs::create_dir_all(folder.join("saves")).unwrap();
        std::fs::write(folder.join("saves/slot1.sav"), "chapter 3").unwrap();
        std::fs::write(folder.join("settings.ini"), "width=2560").unwrap();
        if !listed {
            std::fs::remove_file(e.root.join("ports/ann__port/shipped.json")).unwrap();
        }
        let id = e.b.ports_installed()[0].id.clone();
        e.b.ports_uninstall(&id, false).unwrap();
        assert!(!e.root.join("ports/ann__port").exists());
        let kept = std::fs::read_dir(e.root.join("gamedata")).unwrap().flatten().next().expect("a kept folder").path().join("v1.2");
        let read = |rel: &str| std::fs::read_to_string(kept.join(rel)).unwrap_or_default();
        assert_eq!((read("saves/slot1.sav"), read("settings.ini")), ("chapter 3".into(), "width=2560".into()), "listed: {listed}");
        assert!(!kept.join("Port.exe").exists());
        assert_eq!(kept.join("data/pak0.bin").exists(), !listed, "only what nobody can tell apart is kept along");
    }
}

#[cfg(windows)]
#[test]
fn a_larp_zip_or_folder_becomes_the_launcher_through_powershell_and_keeps_its_saves_on_reinstall() {
    let e = Env::new();
    let z = zip_of(&[("bin/larp.exe", b"x"), ("bin/launch.ps1", b"# go"), ("options.ini", b"game_dir =\n"), ("configure.cmd", b""), ("README.txt", b"hi")]);
    let zip_path = e.scratch.path().join("larp.zip");
    std::fs::write(&zip_path, &z).unwrap();
    let done = e.b.ports_use_folder("larp", &zip_path.display().to_string()).unwrap();
    assert!(done.launcher.standalone && done.launcher.exe.to_lowercase().ends_with("powershell.exe") && done.launcher.args.contains("launch.ps1"));
    assert!(done.note.contains("configure.cmd"));
    // the person's saves survive a second install of the same package
    let live = e.root.join("ports/larp/current");
    std::fs::create_dir_all(live.join("data")).unwrap();
    std::fs::write(live.join("data/save.bin"), b"mine").unwrap();
    std::fs::write(live.join("options.ini"), b"game_dir = D:\\Game\n").unwrap();
    let again = e.b.ports_use_folder("larp", &zip_path.display().to_string()).unwrap();
    assert_eq!(std::fs::read(live.join("data/save.bin")).unwrap(), b"mine");
    assert!(again.note.is_empty(), "the folder is already named in options.ini");
    // an unpacked folder is used where it is; anything else is refused
    assert!(e.b.ports_use_folder("larp", &live.display().to_string()).is_ok());
    assert!(e.b.ports_use_folder("larp", &e.scratch.path().display().to_string()).is_err());
}

#[cfg(target_os = "linux")]
#[test]
fn pengvin_is_cloned_built_by_its_own_script_and_becomes_the_launcher() {
    use std::os::unix::fs::PermissionsExt;
    let e = Env::new();
    let tools = e.scratch.path().join("tools");
    std::fs::create_dir_all(&tools).unwrap();
    let script = |dir: &std::path::Path, name: &str, body: &str| {
        let p = dir.join(name);
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    for t in ["git", "rustup", "cargo", "cc", "glslangValidator"] {
        script(&tools, t, "exit 0");
    }
    // a fake `rad clone ... <dest>` that leaves the author's installer in <dest>
    script(&tools, "rad", "for last; do :; done; mkdir -p \"$last\"; printf '%s\\n' 'mkdir -p \"$XDG_DATA_HOME/PengVIn/current\"' 'printf \"#!/bin/sh\\\\n\" > \"$XDG_DATA_HOME/PengVIn/current/pengvin\"' 'chmod +x \"$XDG_DATA_HOME/PengVIn/current/pengvin\"' > \"$last/install.sh\"");
    let (home, data) = (e.scratch.path().join("home"), e.scratch.path().join("data"));
    std::fs::create_dir_all(&home).unwrap();
    // missing tools are named, and nothing is started
    let err = e.b.pengvin_install_with(&home, &data, &e.scratch.path().join("empty").display().to_string()).unwrap_err();
    assert!(crate::error::user_message(&err).contains("Radicle"));
    let done = e.b.pengvin_install_with(&home, &data, &format!("{}:/usr/bin:/bin", tools.display())).unwrap();
    assert!(done.launcher.exe.ends_with("cores/pengvin/pengvin-core") && done.launcher.args == "horizon-core run" && done.launcher.standalone);
    assert_eq!(e.b.active_port().as_deref(), Some("pengvin"));
    assert_eq!(e.b.launcher_get(), done.launcher);
    // the same address only; anything else is not this port
    assert!(e.b.ports_plan("https://radicle.network/nodes/x/rad:z2K8fticzSEZb5PF9YDFk2GHY3V3b").unwrap().source);
}

mod saves_ports;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod pengvin;

#[test]
fn installed_ports_share_the_saves_keep_their_own_shaders_and_take_the_shaders_off_only_when_asked() {
    use super::port_store::InstalledPort;
    let e = Env::new();
    let port = |id: &str, home: &std::path::Path, folder: String, own: bool| {
        std::fs::create_dir_all(home).unwrap();
        let exe = home.join(format!("{id}.exe"));
        std::fs::write(&exe, b"x").unwrap();
        InstalledPort { id: id.into(), name: id.into(), url: String::new(), exe: exe.display().to_string(), args: String::new(), standalone: true, folder, home: home.display().to_string(), own_folder: own }
    };
    // the first port is a folder the person owns and already has a save in it
    let mine = e.scratch.path().join("mine");
    std::fs::create_dir_all(mine.join("data")).unwrap();
    std::fs::write(mine.join("data/story.sav"), b"chapter 3").unwrap();
    e.b.register_port(port("larp", &mine, String::new(), true)).unwrap();
    assert_eq!(std::fs::read(e.root.join("gamedata/saves/story.sav")).unwrap(), b"chapter 3", "the saves moved to the shared folder");
    assert_eq!(std::path::PathBuf::from(e.b.saves_get().unwrap().dir), e.root.join("gamedata").join("saves"), "snapshots watch it");
    // a second port, installed by HorizonMods, with a save of its own that must not be lost
    let second = e.root.join("ports/sample/current");
    std::fs::create_dir_all(second.join("data")).unwrap();
    std::fs::write(second.join("data/old.sav"), b"other").unwrap();
    e.b.register_port(port("sample", &second, e.root.join("ports/sample").display().to_string(), false)).unwrap();
    assert_eq!(std::fs::read(second.join("data/story.sav")).unwrap(), b"chapter 3", "the story carries over to the other port");
    assert!(std::fs::read_dir(&second).unwrap().flatten().any(|d| d.file_name().to_string_lossy().starts_with("data.hz-before-")), "what it had is set aside, not deleted");
    std::fs::write(second.join("data/new.sav"), b"chapter 4").unwrap();
    assert_eq!(std::fs::read(mine.join("data/new.sav")).unwrap(), b"chapter 4", "progress made in one port shows in the other");
    // each port's shaders are its own
    std::fs::write(second.join("cache/shader.bin"), b"compiled").unwrap();
    assert!(!mine.join("cache").exists());
    let view = e.b.ports_installed();
    assert_eq!(view.iter().filter(|p| p.active).map(|p| p.id.as_str()).collect::<Vec<_>>(), ["sample"]);
    assert_eq!(view.iter().find(|p| p.id == "sample").unwrap().cache_bytes, Some(8));
    // switching
    e.b.ports_activate("larp").unwrap();
    assert!(e.b.launcher_get().exe.ends_with("larp.exe"));
    assert!(e.b.ports_activate("nothing").is_err());
    // taking a port off keeps the saves and, unless asked, the shaders
    e.b.ports_uninstall("sample", false).unwrap();
    assert!(!second.exists());
    assert_eq!(std::fs::read(e.root.join("gamedata/saves/new.sav")).unwrap(), b"chapter 4");
    assert_eq!(std::fs::read(e.root.join("ports-data/sample/cache/shader.bin")).unwrap(), b"compiled");
    assert_eq!(e.b.ports_installed().len(), 1);
    // installed again, it finds its shaders and the story at once
    std::fs::create_dir_all(second.join("data")).unwrap();
    e.b.register_port(port("sample", &second, e.root.join("ports/sample").display().to_string(), false)).unwrap();
    assert_eq!(std::fs::read(second.join("cache/shader.bin")).unwrap(), b"compiled");
    assert_eq!(std::fs::read(second.join("data/new.sav")).unwrap(), b"chapter 4");
    e.b.ports_uninstall("sample", true).unwrap();
    assert!(!e.root.join("ports-data/sample").exists());
    assert_eq!(std::fs::read(e.root.join("gamedata/saves/new.sav")).unwrap(), b"chapter 4");
    // the last one: the person's own folder is kept and gets a real copy of the saves back; then there is no launcher
    e.b.ports_uninstall("larp", false).unwrap();
    assert_eq!(std::fs::read(mine.join("data/new.sav")).unwrap(), b"chapter 4");
    assert!(std::fs::read_link(mine.join("data")).is_err());
    assert!(e.b.ports_installed().is_empty() && e.b.launcher_get().exe.is_empty());
}

#[test]
fn a_zip_with_an_unsafe_name_or_no_clear_program_is_refused_and_leaves_nothing() {
    let e = Env::new();
    for files in [vec![("../evil.exe", &b"x"[..]), ("Port.exe", b"p")], vec![("a/one.exe", b"1"), ("b/two.exe", b"2")], vec![("readme.md", b"r")]] {
        let z = zip_of(&files);
        let url = fake_release(&e, &[("port.zip", z.clone(), Some(sha(&z)))]);
        assert!(e.b.ports_install("Ann Port", &url, false).is_err());
        assert!(e.b.launcher_get().exe.is_empty());
        assert!(!e.root.join("ports/ann__port/unpack.part").exists() && !e.root.join("evil.exe").exists());
    }
}

#[test]
fn a_port_without_a_ready_to_run_exe_says_so_and_changes_nothing() {
    let e = Env::new();
    let url = fake_release(&e, &[("port-1.2.msi", b"z".to_vec(), None), ("Port-Setup.exe", b"i".to_vec(), None)]);
    assert!(crate::error::user_message(&e.b.ports_plan(&url).unwrap_err()).contains("no ready-to-run .exe"));
    assert!(e.b.ports_install("Ann Port", &url, true).is_err());
    assert!(e.b.launcher_get().exe.is_empty());
}

mod game;

#[test]
fn the_console_build_is_recognised_by_its_exe_name() {
    assert!(Backend::console_build_for_test(std::path::Path::new("C:/g/game_scarlett_master.exe")));
    assert!(!Backend::console_build_for_test(std::path::Path::new("C:/g/Game.exe")));
}

#[test]
fn reset_to_stock_works_without_account_and_with_a_destroyed_database() {
    let e = Env::new();
    let stock = e.snapshot();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    assert_ne!(e.snapshot(), stock);

    let Env { root, game, scratch, rec, api, http, procs, spawner, b, .. } = e;
    wait_until("background threads", || Arc::strong_count(&b) == 1);
    drop(b);
    std::fs::write(root.join("vault.db"), b"this is not a database").unwrap();
    let b = open(&root, scratch.path(), &rec, &api, &http, &procs, &spawner);
    assert!(matches!(b.account_get(), super::dto::Account::Guest));
    assert!(b.vault().notices(false).unwrap().iter().any(|n| n.kind == "database"), "the user is told the library was reset");
    b.reset_to_stock().unwrap();
    assert_eq!(snapshot(&game), stock);
    assert!(root.read_dir().unwrap().any(|f| f.unwrap().file_name().to_string_lossy().contains("corrupt")), "the damaged file is kept");
}

/// A lock, a read error or missing rights say nothing about the file: it must not be set aside as damaged.
#[cfg(unix)]
#[test]
fn a_library_that_cannot_be_opened_right_now_is_left_where_it_is() {
    use std::os::unix::fs::PermissionsExt;
    let e = Env::new();
    e.b.set_kv("mine", "kept").unwrap();
    let Env { root, scratch, rec, api, http, procs, spawner, b, .. } = e;
    wait_until("background threads", || Arc::strong_count(&b) == 1);
    drop(b);
    let db = root.join("vault.db");
    std::fs::set_permissions(&db, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::File::open(&db).is_ok() {
        return; // run as root: nothing can be made unreadable
    }
    let b = open(&root, scratch.path(), &rec, &api, &http, &procs, &spawner);
    assert!(b.vault().notices(false).unwrap().iter().any(|n| n.kind == "database"));
    wait_until("background threads", || Arc::strong_count(&b) == 1);
    drop(b);
    std::fs::set_permissions(&db, std::fs::Permissions::from_mode(0o600)).unwrap();
    let b = open(&root, scratch.path(), &rec, &api, &http, &procs, &spawner);
    assert_eq!(b.kv("mine").as_deref(), Some("kept"));
}

#[test]
fn nothing_changes_while_the_game_runs() {
    let e = Env::new();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    *lock(&e.procs.0) = vec!["Game.exe".into()];
    assert!(e.b.library_set_enabled("ann/one", false).is_err());
    assert!(e.b.launch(LaunchMode::Modded).is_err());
    assert!(e.b.reset_to_stock().is_err());
    assert!(e.b.library_uninstall("ann/one").is_err());
    assert_eq!(e.b.launch_state().phase, LaunchPhase::Failed);
}

mod safe_launch;

#[test]
fn a_game_that_stops_with_an_error_after_a_modded_launch_says_so_and_points_to_safe_launch() {
    let e = Env::new();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    *lock(&e.spawner.crash_when_exists) = Some("horizon/a.cfg".into());
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    let s = e.b.launch_state();
    assert_eq!(s.phase, LaunchPhase::Failed);
    assert!(s.message.contains("crashed") && s.message.contains("Safe launch"), "{}", s.message);
    let notices = e.b.notices_unread().unwrap();
    assert!(notices.iter().any(|n| n.body.contains("Safe launch")), "the message waits for a player who looked away: {notices:?}");
    // a clean exit is just "closed"
    *lock(&e.spawner.crash_when_exists) = None;
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    assert_eq!(e.b.launch_state().phase, LaunchPhase::Idle);
}

#[test]
fn safe_launch_isolates_the_crashing_mod() {
    let e = Env::new();
    for (i, n) in ["a", "b", "c", "d", "e"].iter().enumerate() {
        e.mod_on(&format!("ann/m{i}"), "1.0.0", &format!("{n}.cfg"));
    }
    *lock(&e.spawner.crash_when_exists) = Some("horizon/d.cfg".into());
    let mut suspect = None;
    for _ in 0..7 {
        e.b.launch(LaunchMode::Safe).unwrap();
        wait_until("the verdict", || e.b.launch_state().phase == LaunchPhase::Bisecting);
        suspect = e.b.launch_state().suspect;
        if suspect.is_some() {
            break;
        }
    }
    assert_eq!(suspect.as_deref(), Some("ann/m3"));
    let title = e.b.library_list().unwrap().into_iter().find(|m| m.ident == "ann/m3").unwrap().title;
    assert!(e.b.launch_state().message.contains(&format!("Found it: {title} makes")));
}

#[test]
fn preview_counts_files_conflicts_and_backups() {
    let e = Env::new();
    std::fs::create_dir_all(e.game.join("horizon")).unwrap();
    std::fs::write(e.game.join("horizon/a.cfg"), b"mine").unwrap();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    e.mod_on("ann/two", "1.0.0", "a.cfg");
    let p = e.b.apply_preview(LaunchMode::Modded).unwrap();
    assert_eq!(p.files_to_write, 1);
    assert_eq!(p.overwrites.len(), 1);
    assert_eq!((p.overwrites[0].from.as_str(), p.overwrites[0].to.as_str()), ("ann/one", "ann/two"));
    assert!(p.warnings.iter().any(|w| w.contains("backed up")));
    assert_eq!(e.b.apply_preview(LaunchMode::Stock).unwrap().files_to_write, 0);
}

#[test]
fn library_install_rejects_bad_files_and_lists_good_ones() {
    let e = Env::new();
    assert!(e.b.library_install_from_file("C:/definitely/missing.hzpack").is_err());
    let txt = e.scratch.path().join("x.txt");
    std::fs::write(&txt, b"x").unwrap();
    assert!(e.b.library_install_from_file(txt.to_str().unwrap()).is_err());

    let slip = e.scratch.path().join("slip.hzpack");
    PackFolder::new("ann/evil", "1.0.0").build_zip(&slip, &[("../escape.txt", b"x")]);
    assert!(e.b.library_install_from_file(slip.to_str().unwrap()).is_err());
    assert!(!e.scratch.path().join("escape.txt").exists());
    assert!(e.b.library_list().unwrap().is_empty());

    let m = e.b.library_install_from_file(e.pack(PackFolder::new("ann/one", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/f")), "one.hzpack").to_str().unwrap()).unwrap();
    assert_eq!((m.ident.as_str(), m.enabled, m.files.clone()), ("ann/one", false, vec!["horizon/f".to_owned()]));
    e.b.library_uninstall("ann/one").unwrap();
    assert!(e.b.library_list().unwrap().is_empty());
}

#[test]
fn pins_options_and_other_revisions() {
    let e = Env::new();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    e.mod_on("ann/one", "2.0.0", "a.cfg");
    let m = &e.b.library_list().unwrap()[0];
    assert_eq!((m.rev.as_str(), m.other_revs.clone()), ("2.0.0", vec!["1.0.0".to_owned()]));
    e.b.library_pin_version("ann/one", Some("1.0.0")).unwrap();
    assert_eq!(e.b.library_list().unwrap()[0].rev, "1.0.0");
    assert!(e.b.library_pin_version("ann/one", Some("9.9.9")).is_err());
    e.b.library_pin_version("ann/one", None).unwrap();
    assert!(e.b.library_set_tunable("ann/one", "nope", json!(1)).is_err());
}

fn ticket_for(e: &Env, ident: &str, rev: &str, pack: &std::path::Path) -> (String, String) {
    let bytes = std::fs::read(pack).unwrap();
    let url = format!("http://localhost:8787/v1/depot/t-{rev}");
    lock(&e.http.0).insert(url.clone(), bytes.clone());
    let t = json!({"url": url, "sha256": hz_pack::hash::sha256_hex(&bytes), "size": bytes.len(), "expiresAt": "x"});
    e.api.on(&format!("mods/{ident}/versions/{rev}/download"), Ok(t.to_string()));
    (url, hz_pack::hash::sha256_hex(&bytes))
}

/// "Update all" with hundreds of mods asks for more tickets than the server hands out in a minute.
#[test]
fn a_ticket_is_asked_for_again_when_the_server_says_when() {
    let e = Env::new();
    let pack = e.pack(PackFolder::new("ann/one", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/f")), "busy.hzpack");
    reviewed(&e, "ann/one", "1.0.0", &pack);
    for (wait, asked) in [("0", 4), ("3600", 1), ("Fri, 01 Jan 2027 00:00:00 GMT", 1)] {
        e.api.on("/download", Err(crate::error::invalid("Too many requests.").with(super::api::RETRY_AFTER, wait)));
        lock(&e.api.seen).clear();
        assert!(e.b.catalog_install("ann/one", Some("1.0.0")).unwrap_err().message.contains("Too many"));
        assert_eq!(lock(&e.api.seen).len(), asked, "{wait}");
    }
    e.api.on("/download", Err(crate::error::invalid("Too many requests.").with(super::api::RETRY_AFTER, "0")));
    lock(&e.api.seen).clear();
    e.b.install_from_server("ann/one", Some("1.0.0"), false).unwrap_err();
    assert_eq!(lock(&e.api.seen).len(), 1, "the background loop does not wait");
}

#[test]
fn catalog_install_queues_downloads_verifies_and_never_enables() {
    let e = Env::new();
    let pack = e.pack(PackFolder::new("ann/one", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/f")), "dl.hzpack");
reviewed(&e, "ann/one", "1.0.0", &pack);
        ticket_for(&e, "ann/one", "1.0.0", &pack);
    let t = e.b.catalog_install("ann/one", Some("1.0.0")).unwrap();
    assert_eq!((t.state, t.ident.as_str()), (TransferState::Queued, "ann/one"));
    wait_until("the transfer", || e.b.transfers_list().iter().all(|t| t.state == TransferState::Done));
    let lib = e.b.library_list().unwrap();
    assert_eq!(lib.len(), 1);
    assert!(!lib[0].enabled, "installing never switches a mod on");
    assert!(!e.events("transfers").is_empty());
    assert!(std::fs::read_dir(&e.b.dirs.downloads).unwrap().next().is_none(), "the pack file is removed after staging");
}

/// The queue can finish a small download before `queue_download` returns; its events must still reach the transfer.
#[test]
fn a_download_that_finishes_at_once_is_not_left_waiting() {
    let e = Env::new();
    let pack = e.pack(PackFolder::new("ann/one", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/f")), "dl.hzpack");
    reviewed(&e, "ann/one", "1.0.0", &pack);
    ticket_for(&e, "ann/one", "1.0.0", &pack);
    super::transfers::AFTER_SUBMIT.set(std::time::Duration::from_millis(100));
    e.b.catalog_install("ann/one", Some("1.0.0")).unwrap();
    wait_until("the transfer", || e.b.transfers_list().iter().all(|t| t.state == TransferState::Done));
    assert_eq!(e.b.library_list().unwrap().len(), 1);
}

/// A worker waiting for a silent server notices a cancel late. Until then the download must not look as if it still ran, and
/// installing again must not be swallowed by the one that is ending.
#[test]
fn a_cancelled_download_is_over_at_once_and_can_be_started_again() {
    let e = Env::new();
    let pack = e.pack(PackFolder::new("ann/one", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/f")), "dl.hzpack");
    reviewed(&e, "ann/one", "1.0.0", &pack);
    ticket_for(&e, "ann/one", "1.0.0", &pack);
    let (answer, silent) = std::sync::mpsc::channel();
    *lock(&e.http.1) = Some(silent);
    let t = e.b.catalog_install("ann/one", Some("1.0.0")).unwrap();
    wait_until("the request", || lock(&e.http.1).is_none());
    e.b.transfer_cancel(&t.id).unwrap();
    let states = || e.b.transfers_list().iter().map(|t| t.state).collect::<Vec<_>>();
    assert_eq!(states(), [TransferState::Cancelled]);
    let row = e.b.vault().transfers().unwrap().remove(0);
    assert_eq!(row.state, hz_vault::TransferState::Cancelled, "closing the app now does not bring it back");
    assert_eq!(e.b.catalog_install("ann/one", Some("1.0.0")).unwrap().state, TransferState::Queued);
    e.b.transfer_cancel(&t.id).unwrap();
    assert_eq!(states(), [TransferState::Cancelled], "changed their mind again");
    e.b.catalog_install("ann/one", Some("1.0.0")).unwrap();
    answer.send(()).unwrap();
    wait_until("the second download", || states() == [TransferState::Done]);
    assert_eq!(e.b.library_list().unwrap().len(), 1);
}

#[test]
fn a_mod_uninstalled_while_its_update_downloads_stays_away() {
    let e = Env::new();
    let pack = |rev: &str| e.pack(PackFolder::new("ann/one", rev).file("f", rev.as_bytes()).place("f", Some("game:/horizon/f")), &format!("{rev}.hzpack"));
    let (old, new) = (pack("1.0.0"), pack("2.0.0"));
    serve_index(&e, 1, json!([{"ident": "ann/one", "releases": [release(&e, "1.0.0", &old), release(&e, "2.0.0", &new)]}]), LIVE);
    ticket_for(&e, "ann/one", "1.0.0", &old);
    ticket_for(&e, "ann/one", "2.0.0", &new);
    let states = || e.b.transfers_list().iter().map(|t| t.state).collect::<Vec<_>>();
    e.b.catalog_install("ann/one", Some("1.0.0")).unwrap();
    wait_until("the first version", || states() == [TransferState::Done]);
    let (answer, silent) = std::sync::mpsc::channel();
    *lock(&e.http.1) = Some(silent);
    let update = e.b.catalog_install("ann/one", Some("2.0.0")).unwrap();
    wait_until("the request", || lock(&e.http.1).is_none());
    e.b.library_uninstall("ann/one").unwrap();
    assert!(e.b.transfers_list().iter().any(|t| t.id == update.id && t.state == TransferState::Cancelled));
    answer.send(()).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300)); // the cancelled download gets its answer now
    assert!(e.b.installed_revs().unwrap().is_empty() && !states().contains(&TransferState::Verifying));
}

/// The check of a large file takes a while, and a cancel in that time is noticed by nobody until it is over.
#[test]
fn a_download_cancelled_while_it_finishes_does_not_come_in_after_all() {
    let e = Env::new();
    let pack = e.pack(PackFolder::new("ann/one", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/f")), "dl.hzpack");
    reviewed(&e, "ann/one", "1.0.0", &pack);
    ticket_for(&e, "ann/one", "1.0.0", &pack);
    let (answer, silent) = std::sync::mpsc::channel();
    *lock(&e.http.1) = Some(silent);
    let t = e.b.catalog_install("ann/one", Some("1.0.0")).unwrap();
    wait_until("the request", || lock(&e.http.1).is_none());
    // what the queue says when it had the whole file before it could stop
    e.b.transfer_cancel(&t.id).unwrap();
    let status = hz_wire::TransferStatus { state: hz_wire::TransferState::Done, done: 1, total: 1, error: None };
    std::fs::write(e.b.dirs.downloads.join("ann__one@1.0.0.hzpack"), std::fs::read(&pack).unwrap()).unwrap();
    e.b.on_wire_event(hz_wire::Event { id: 0, status });
    assert_eq!(e.b.transfers_list()[0].state, TransferState::Cancelled);
    answer.send(()).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(e.b.library_list().unwrap().is_empty() && std::fs::read_dir(&e.b.dirs.downloads).unwrap().next().is_none());
}

/// A paused download, one behind a few large ones, and one on a PC that slept: the link is older than the ten minutes it lasts.
#[test]
fn a_download_whose_link_ran_out_gets_a_new_one_by_itself() {
    let e = Env::new();
    let pack = e.pack(PackFolder::new("ann/one", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/f")), "dl.hzpack");
    reviewed(&e, "ann/one", "1.0.0", &pack);
    let (url, sha) = ticket_for(&e, "ann/one", "1.0.0", &pack);
    let bytes = lock(&e.http.0).insert(url, Vec::new()).unwrap();
    let (answer, silent) = std::sync::mpsc::channel();
    *lock(&e.http.1) = Some(silent);
    let t = e.b.catalog_install("ann/one", Some("1.0.0")).unwrap();
    // the next link the server makes is good
    let fresh = "http://localhost:8787/v1/depot/fresh";
    lock(&e.http.0).insert(fresh.into(), bytes.clone());
    e.api.on("mods/ann/one/versions/1.0.0/download", Ok(json!({"url": fresh, "sha256": sha, "size": bytes.len(), "expiresAt": "x"}).to_string()));
    answer.send(()).unwrap();
    wait_until("the download", || e.b.transfers_list().iter().any(|t| matches!(t.state, TransferState::Done | TransferState::Failed)));
    let rows = e.b.transfers_list();
    assert!(rows.len() == 1 && rows[0].id == t.id && rows[0].state == TransferState::Done, "{rows:?}");
}

#[test]
fn a_download_cancelled_while_a_new_link_is_asked_for_stays_cancelled() {
    let e = Env::new();
    let pack = e.pack(PackFolder::new("ann/one", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/f")), "dl.hzpack");
    reviewed(&e, "ann/one", "1.0.0", &pack);
    let (url, _) = ticket_for(&e, "ann/one", "1.0.0", &pack);
    lock(&e.http.0).insert(url, Vec::new());
    let busy = AppError::new(ErrorCode::Io, "busy").with(super::api::RETRY_AFTER, 1);
    let (answer, silent) = std::sync::mpsc::channel();
    *lock(&e.http.1) = Some(silent);
    let t = e.b.catalog_install("ann/one", Some("1.0.0")).unwrap();
    e.api.on("mods/ann/one/versions/1.0.0/download", Err(busy)); // so that asking takes a second
    answer.send(()).unwrap();
    wait_until("the question", || lock(&e.api.seen).iter().filter(|c| c.contains("/download")).count() == 2);
    assert_eq!(e.b.transfers_list()[0].state, TransferState::Queued);
    assert!(e.b.transfer_pause(&t.id).is_err());
    e.b.transfer_cancel(&t.id).unwrap();
    ticket_for(&e, "ann/one", "1.0.0", &pack);
    std::thread::sleep(std::time::Duration::from_millis(1800));
    assert_eq!(e.b.transfers_list()[0].state, TransferState::Cancelled);
    assert!(e.b.library_list().unwrap().is_empty());
}

#[test]
fn a_link_that_is_refused_at_once_is_not_asked_for_again_and_again() {
    let e = Env::new();
    let pack = e.pack(PackFolder::new("ann/one", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/f")), "dl.hzpack");
    reviewed(&e, "ann/one", "1.0.0", &pack);
    let (url, _) = ticket_for(&e, "ann/one", "1.0.0", &pack);
    lock(&e.http.0).insert(url, Vec::new());
    let asked = || lock(&e.api.seen).iter().filter(|c| c.contains("/download")).count();
    e.b.catalog_install("ann/one", Some("1.0.0")).unwrap();
    wait_until("the end", || e.b.transfers_list()[0].state == TransferState::Failed);
    assert_eq!((asked(), e.b.transfers_list()[0].error.as_deref()), (2, Some(hz_wire::LINK_RAN_OUT)));
}

/// "Try again" that worked left the failed row beside the new one, with its own "Try again", for ever.
#[test]
fn a_version_has_one_row_however_often_it_is_tried() {
    let e = Env::new();
    let pack = e.pack(PackFolder::new("ann/one", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/f")), "dl.hzpack");
    reviewed(&e, "ann/one", "1.0.0", &pack);
    let (url, _) = ticket_for(&e, "ann/one", "1.0.0", &pack);
    let bytes = lock(&e.http.0).remove(&url).unwrap();
    let states = || e.b.transfers_list().iter().map(|t| t.state).collect::<Vec<_>>();
    for _ in 0..2 {
        e.b.catalog_install("ann/one", Some("1.0.0")).unwrap();
        wait_until("the failure", || states() == [TransferState::Failed]);
    }
    lock(&e.http.0).insert(url, bytes);
    e.b.catalog_install("ann/one", Some("1.0.0")).unwrap();
    wait_until("the download", || states() == [TransferState::Done]);
    *lock(&e.b.book) = Default::default();
    e.b.load_transfer_history();
    assert_eq!(states(), [TransferState::Done], "nor after a restart");
}

#[test]
fn files_of_downloads_that_are_over_are_cleared_at_the_start_and_a_whole_one_is_not_fetched_again() {
    use hz_vault::TransferState as Db;
    let e = Env::new();
    let pack = e.pack(PackFolder::new("ann/one", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/f")), "dl.hzpack");
    reviewed(&e, "ann/one", "1.0.0", &pack);
    let (url, _) = ticket_for(&e, "ann/one", "1.0.0", &pack);
    lock(&e.http.0).remove(&url).unwrap(); // the server has it no more, so only the file that is here can be used
    for (ident, state, file) in [("ann/one", Db::Running, ".hzpack"), ("ann/two", Db::Cancelled, ".hzpack.part"), ("ann/three", Db::Done, ".hzpack"), ("ann/four", Db::Failed, ".hzpack.part"), ("ann/five", Db::Failed, ".hzpack")] {
        let dest = e.b.dirs.downloads.join(format!("{}@1.0.0.hzpack", ident.replace('/', "__")));
        let row = e.b.vault().add_transfer("https://x.test/f", dest.to_str().unwrap(), Some(ident), 1).unwrap();
        e.b.vault().update_transfer(row.id, state, 5, Some(9), None).unwrap();
        std::fs::copy(&pack, dest.with_extension(&file[1..])).unwrap();
    }
    std::fs::copy(&pack, e.b.dirs.downloads.join("ann__nobody@1.0.0.hzpack.part")).unwrap();
    e.b.load_transfer_history();
    e.b.continue_downloads();
    wait_until("the download", || e.b.transfers_list().iter().any(|t| t.ident == "ann/one" && t.state == TransferState::Done));
    let mut left: Vec<_> = std::fs::read_dir(&e.b.dirs.downloads).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
    left.sort();
    assert_eq!(left, ["ann__five@1.0.0.hzpack.part", "ann__four@1.0.0.hzpack.part"]);
}

#[test]
fn a_download_cut_off_by_closing_the_app_goes_on_at_the_next_start_and_a_paused_one_waits() {
    use hz_vault::TransferState as Db;
    let e = Env::new();
    let pack = e.pack(PackFolder::new("ann/one", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/f")), "dl.hzpack");
    reviewed(&e, "ann/one", "1.0.0", &pack);
    ticket_for(&e, "ann/one", "1.0.0", &pack);
    for (ident, state) in [("ann/one", Db::Running), ("ann/two", Db::Paused)] {
        let dest = e.b.dirs.downloads.join(format!("{}@1.0.0.hzpack", ident.replace('/', "__")));
        let row = e.b.vault().add_transfer("https://x.test/f", dest.to_str().unwrap(), Some(ident), 1).unwrap();
        e.b.vault().update_transfer(row.id, state, 5, Some(9), None).unwrap();
    }
    e.b.load_transfer_history();
    e.b.continue_downloads();
    wait_until("the download", || e.b.transfers_list().iter().any(|t| t.state == TransferState::Done));
    let seen: Vec<_> = e.b.transfers_list().iter().map(|t| (t.ident.clone(), t.state)).collect();
    assert_eq!(seen, [("ann/two".to_owned(), TransferState::Failed), ("ann/one".to_owned(), TransferState::Done)]);
    // the row that was taken over does not come back
    *lock(&e.b.book) = Default::default();
    e.b.load_transfer_history();
    assert_eq!(e.b.transfers_list().len(), 2);
}

#[test]
fn repair_downloads_a_damaged_platform_mod_again_and_refuses_the_rest() {
    let e = Env::new();
    let pack = e.pack(PackFolder::new("ann/one", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/f")), "dl.hzpack");
reviewed(&e, "ann/one", "1.0.0", &pack);
        ticket_for(&e, "ann/one", "1.0.0", &pack);
    e.b.catalog_install("ann/one", Some("1.0.0")).unwrap();
    wait_until("the transfer", || e.b.transfers_list().iter().all(|t| t.state == TransferState::Done));
    assert!(!e.b.library_list().unwrap()[0].damaged);
    assert!(e.b.library_repair("ann/one").is_err(), "a healthy mod is left alone");

    std::fs::remove_dir_all(e.b.staged_dir("ann/one", "1.0.0")).unwrap();
    assert!(e.b.library_list().unwrap()[0].damaged);
    e.b.library_repair("ann/one").unwrap();
    wait_until("the second transfer", || e.b.transfers_list().iter().all(|t| t.state == TransferState::Done));
    assert!(!e.b.library_list().unwrap()[0].damaged, "the files are back");

    e.mod_on("ann/mine", "1.0.0", "b.cfg");
    std::fs::remove_dir_all(e.b.staged_dir("ann/mine", "1.0.0")).unwrap();
    assert!(e.b.library_repair("ann/mine").is_err(), "a mod from a file has no server copy");
}

#[test]
fn a_download_that_is_not_what_was_promised_fails() {
    let e = Env::new();
    let pack = e.pack(PackFolder::new("ann/other", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/f")), "swap.hzpack");
reviewed(&e, "ann/one", "1.0.0", &pack);
        let (url, sha) = ticket_for(&e, "ann/one", "1.0.0", &pack);
    assert_eq!(sha.len(), 64);
    assert!(lock(&e.http.0).contains_key(&url));
    e.b.catalog_install("ann/one", Some("1.0.0")).unwrap();
    wait_until("failure", || e.b.transfers_list().iter().any(|t| t.state == TransferState::Failed));
    assert!(e.b.library_list().unwrap().is_empty());
    assert!(e.b.transfers_list()[0].error.as_deref().unwrap_or_default().contains("ann/other"));
}

#[test]
fn download_tickets_must_point_at_our_server() {
    let e = Env::new();
    let t = json!({"url": "https://evil.example/pack", "sha256": "a".repeat(64), "size": 10, "expiresAt": "x"});
    e.api.on("mods/ann/one/versions/1.0.0/download", Ok(t.to_string()));
    assert!(e.b.catalog_install("ann/one", Some("1.0.0")).is_err());
    assert!(e.b.catalog_install("../../etc", Some("1.0.0")).is_err());
    assert!(e.b.catalog_install("ann/one", Some("latest")).is_err());
    assert!(e.b.transfers_list().is_empty());
}

#[test]
fn a_version_the_server_names_is_checked_before_it_becomes_a_file_name() {
    let e = Env::new();
    let pack = e.pack(PackFolder::new("ann/one", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/f")), "dl.hzpack");
    reviewed(&e, "ann/one", "1.0.0", &pack);
    // a mod the reviewed list does not know: its newest version comes from the server's own details
    e.api.on("mods/ann/two", Ok(json!({"versions": [{"rev": "../../../x", "status": "published"}]}).to_string()));
    let err = e.b.catalog_install("ann/two", None).unwrap_err();
    assert!(err.message.contains("not a valid version"), "{err}");
    assert!(e.b.transfers_list().is_empty());
}

#[test]
fn offline_catalog_serves_the_cache_and_says_so() {
    let e = Env::new();
    assert!(e.b.catalog_discover().is_err(), "nothing cached yet");
    assert!(!e.b.is_online());
    e.api.on("discover", Ok(json!({"sections": []}).to_string()));
    assert_eq!(e.b.catalog_discover().unwrap(), json!({"sections": []}));
    assert!(e.b.is_online());
    e.api.on("discover", Err(offline("down")));
    assert_eq!(e.b.catalog_discover().unwrap(), json!({"sections": []}), "falls back to the last good answer");
    assert!(e.events("online").iter().any(|v| v == &json!(false)));
    assert!(e.b.catalog_search(json!({"q": "x"})).is_err(), "search has no cache");
    assert!(e.b.catalog_search(json!({"class": "evil"})).is_err());
}

#[test]
fn cached_catalog_pages_go_with_the_account_and_18_plus_ones_are_kept_apart() {
    let e = Env::new();
    for (k, v) in [("account.token", "tok"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    let nsfw = |on: bool| e.b.settings_update(super::dto::SettingsPatch { nsfw: Some(on), ..Default::default() }).unwrap();
    nsfw(true);
    e.api.on("discover", Ok(json!({"sections": ["adult"]}).to_string()));
    e.api.on("mods/ann/spicy", Ok(json!({"ident": "ann/spicy", "nsfw": true}).to_string()));
    e.b.catalog_discover().unwrap();
    e.b.catalog_detail("ann/spicy").unwrap();
    e.api.on("discover", Err(offline("down")));
    e.api.on("mods/ann/spicy", Err(offline("down")));
    assert_eq!(e.b.catalog_discover().unwrap(), json!({"sections": ["adult"]}));
    // with 18+ off, the offline copies are not the 18+ ones
    nsfw(false);
    assert!(e.b.catalog_discover().is_err() && e.b.catalog_detail("ann/spicy").is_err());
    // an 18+ page that comes while 18+ is off is shown, but not kept
    e.api.on("mods/ann/spicy", Ok(json!({"ident": "ann/spicy", "nsfw": true}).to_string()));
    e.b.catalog_detail("ann/spicy").unwrap();
    e.api.on("mods/ann/spicy", Err(offline("down")));
    assert!(e.b.catalog_detail("ann/spicy").is_err());
    // signing out takes every cached page with it, so the next person on this PC sees none of them offline
    e.b.account_sign_out().unwrap();
    nsfw(true);
    assert!(e.b.catalog_discover().is_err() && e.b.catalog_detail("ann/spicy").is_err());
    assert!(e.b.kv("cache.discover.18").is_none() && e.b.kv("cache.detail.18.ann/spicy").is_none());
}

#[test]
fn offline_discover_shows_the_pages_browsed_earlier_and_says_plainly_what_it_cant() {
    let e = Env::new();
    let page = |n: u64| json!({"items": [{"ident": format!("ann/p{n}")}], "total": 2, "facets": {"class": [], "topic": []}});
    let trending = json!({"sort": "trending", "page": 1});
    e.api.on("mods?sort=trending&page=1", Ok(page(1).to_string()));
    e.api.on("mods?sort=trending&page=2", Ok(page(2).to_string()));
    e.api.on("mods?q=", Ok(page(3).to_string()));
    assert_eq!(e.b.catalog_search(trending.clone()).unwrap(), page(1));
    assert_eq!(e.b.catalog_search(json!({"sort": "trending", "page": 2})).unwrap(), page(2));
    e.b.catalog_search(json!({"q": "night", "sort": "trending", "page": 1})).unwrap();

    e.api.on("mods", Err(offline("down")));
    assert_eq!(e.b.catalog_search(trending).unwrap(), page(1), "what was browsed comes back");
    assert_eq!(e.b.catalog_search(json!({"sort": "trending", "page": 2})).unwrap(), page(2));
    let typed = e.b.catalog_search(json!({"q": "night", "sort": "trending", "page": 1})).unwrap_err();
    assert!(typed.message.starts_with("Searching needs the HorizonMods server") && crate::error::is_offline(&typed), "{}", typed.message);
    let never = crate::error::user_message(&e.b.catalog_search(json!({"sort": "new", "page": 1})).unwrap_err());
    assert!(never.contains("not loaded earlier") && !never.contains("mods?"), "{never}");

    // a page with 18+ mods is kept apart: only a request for 18+ mods gets it back
    e.api.on("nsfw=1", Ok(json!({"items": [{"ident": "ann/adult"}], "total": 1, "facets": {"class": [], "topic": []}}).to_string()));
    e.b.settings_update(super::dto::SettingsPatch { nsfw: Some(true), ..Default::default() }).unwrap();
    e.b.catalog_search(json!({"sort": "rating", "page": 1})).unwrap();
    e.api.on("mods", Err(offline("down")));
    e.b.settings_update(super::dto::SettingsPatch { nsfw: Some(false), ..Default::default() }).unwrap();
    assert!(e.b.catalog_search(json!({"sort": "rating", "page": 1})).is_err());
}

#[test]
fn atlas_is_verified_cached_and_survives_offline() {
    use base64::Engine;
    use ed25519_dalek::{Signer, SigningKey};
    let e = Env::new();
    let atlas = json!({"schema":1,"game":"horizon","issuedAt":"2026-12-01T00:00:00Z","builds":[{"id":"b1","exeVersion":"1.0.2.1","hooks":["pulse"]}]});
    let sig = SigningKey::from_bytes(&[0x44; 32]).sign(hz_atlas::canon::canonical_json(&atlas).as_bytes());
    let signed = json!({"atlas": atlas, "keyId": hz_atlas::keys::DEV_KEY_ID, "signature": base64::engine::general_purpose::STANDARD.encode(sig.to_bytes())});
    e.api.on("atlas", Ok(signed.to_string()));
    e.b.refresh_atlas().unwrap();
    assert!(e.b.dirs.atlas.exists());

    let mut tampered = signed.clone();
    tampered["atlas"]["builds"][0]["hooks"] = json!(["evil"]);
    e.api.on("atlas", Ok(tampered.to_string()));
    assert!(e.b.refresh_atlas().is_err(), "a bad signature is refused");
    assert!(std::fs::read_to_string(&e.b.dirs.atlas).unwrap().contains("pulse"), "the good copy stays");
}

#[test]
fn loadouts_lifecycle_and_files() {
    let e = Env::new();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    let list = e.b.loadouts_list().unwrap();
    assert_eq!((list.len(), list[0].active, list[0].enabled_count), (1, true, 1));
    let night = e.b.loadouts_create("Night").unwrap();
    assert!(e.b.loadouts_create("Night").is_err(), "names are unique");
    assert!(e.b.loadouts_create("  ").is_err());
    assert_eq!(e.b.loadouts_rename(&night.id, " Evening ").unwrap().name, "Evening");
    assert!(e.b.loadouts_rename(&night.id, "Default").is_err(), "names are unique");
    assert!(e.b.loadouts_rename(&night.id, "  ").is_err());
    // the first loadout is found by its number, not by its name: renamed, no second "Default" appears
    let first = e.b.loadouts_list().unwrap()[0].id.clone();
    e.b.loadouts_rename(&first, "Mine").unwrap();
    assert_eq!(e.b.loadouts_list().unwrap().len(), 2);
    e.b.loadouts_rename(&first, "Default").unwrap();
    e.b.loadouts_rename(&night.id, "Night").unwrap();
    let copy = e.b.loadouts_duplicate(&list[0].id).unwrap();
    assert!(copy.name.ends_with("copy"));
    assert!(e.b.loadouts_remove(&list[0].id).is_err(), "the active loadout stays");

    let path = e.scratch.path().join("night.hzloadout");
    e.b.loadouts_export(&copy.id, path.to_str().unwrap()).unwrap();
    assert!(e.b.loadouts_export(&copy.id, e.scratch.path().join("x.txt").to_str().unwrap()).is_err());
    let imported = e.b.loadouts_import(path.to_str().unwrap()).unwrap();
    assert_eq!(imported.name, format!("{} (2)", copy.name), "a taken name is numbered");
    assert!(e.b.loadouts_import(e.scratch.path().join("data/vault.db").to_str().unwrap()).is_err());

    e.b.loadouts_activate(&night.id).unwrap();
    assert!(!e.b.library_list().unwrap()[0].enabled, "the empty loadout has nothing switched on");
    e.b.loadouts_remove(&list[0].id).unwrap();
    assert!(e.b.loadouts_remove("nonsense").is_err());
}

mod library_rules;

#[test]
fn sequence_validation_auto_sort_and_clashes() {
    let e = Env::new();
    let dep = PackFolder::new("ann/app", "1.0.0").needs("ann/lib", "*").file("f", b"app").place("f", Some("game:/horizon/x"));
    let lib = PackFolder::new("ann/lib", "1.0.0").file("f", b"lib").place("f", Some("game:/horizon/x"));
    for (p, f) in [(dep, "app.hzpack"), (lib, "lib.hzpack")] {
        e.b.library_install_from_file(e.pack(p, f).to_str().unwrap()).unwrap();
    }
    e.b.library_set_enabled("ann/app", true).unwrap();
    e.b.library_set_enabled("ann/lib", true).unwrap();
    let s = e.b.sequence_get().unwrap();
    assert_eq!(s.order, ["ann/app", "ann/lib"]);
    assert_eq!(s.clashes.len(), 1);
    assert_eq!((s.clashes[0].kind, s.clashes[0].winner.as_deref()), ("file", Some("ann/app")), "the dependent loads later and wins");

    assert!(e.b.sequence_set(&["ann/app".into()], &[]).is_err(), "must list every mod");
    assert!(e.b.sequence_set(&["ann/app".into(), "ann/app".into()], &[]).is_err());
    assert!(e.b.sequence_set(&s.order, &["ghost/x".into()]).is_err());
    let sorted = e.b.sequence_auto_sort().unwrap();
    assert_eq!(sorted.order, ["ann/lib", "ann/app"]);
    let swapped = e.b.sequence_set(&["ann/app".into(), "ann/lib".into()], &["ann/app".into()]).unwrap();
    assert_eq!(swapped.locked, ["ann/app"]);
}

#[test]
fn settings_persist_and_ignore_unknown_fields() {
    let e = Env::new();
    e.b.set_kv("settings", r#"{"crashReports":true,"telemetry":false,"channel":"beta","streamerMode":true}"#).unwrap();
    assert!(e.b.settings_get().stored.streamer_mode, "settings saved by an older version still load");
    e.b.set_kv("settings", "{}").unwrap();
    let patch: super::dto::SettingsPatch = serde_json::from_value(json!({"nsfw": true, "onboarded": true, "dataDir": "C:/evil"})).unwrap();
    let s = e.b.settings_update(patch).unwrap();
    assert!(s.stored.nsfw && s.stored.onboarded);
    assert_eq!(s.data_dir, e.root.display().to_string());
    let v = serde_json::to_value(&s).unwrap();
    assert_eq!((v["dataDir"].is_string(), v["streamerMode"].clone(), v["updatePolicy"].clone()), (true, json!(false), json!("notify")));
}

#[test]
fn time_with_an_applied_mod_is_counted_while_the_game_runs_and_goes_to_the_server_before_a_rating() {
    let e = Env::new();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    e.b.count_playtime();
    assert_eq!(e.b.played_minutes("ann/one"), 0, "the game is not running");
    *lock(&e.procs.0) = vec!["Game.exe".into()];
    e.b.count_playtime();
    assert_eq!(e.b.played_minutes("ann/one"), 0, "a guest's play is not counted: there is no one to credit it to");

    assert!(e.b.catalog_rate("ann/one", 5).is_err(), "rating needs a sign-in");
    e.b.set_kv("account.token", "tok").unwrap();
    e.b.set_kv("account.handle", "Bob").unwrap();
    e.api.on("playtime", Ok("{}".into()));
    // ticks that come 45 s apart count 45 s each (issue 74), not one 30-second step
    for _ in 0..20 {
        e.clock.advance(45);
        e.b.count_playtime();
    }
    assert_eq!((e.b.played_minutes("ann/one"), e.b.played_minutes("ann/other")), (15, 0));
    let sent = lock(&e.api.seen).iter().filter(|s| s.starts_with("PUT ") && s.ends_with("/mods/ann/one/playtime")).count();
    assert!(sent >= 3, "sent every 5 minutes while the game runs, not only when the rating panel opens: {sent}");
    // another account on the same PC starts from zero (issue 68)
    e.b.set_kv("account.handle", "carol").unwrap();
    assert_eq!(e.b.played_minutes("ann/one"), 0);
    e.b.set_kv("account.handle", "bob").unwrap();
    assert_eq!(e.b.played_minutes("ann/one"), 15, "handles are matched case-insensitively");
    lock(&e.api.seen).clear();
    e.api.on("ratings", Ok(json!({ "stars": 5, "average": 5.0, "count": 1 }).to_string()));
    assert_eq!(e.b.catalog_rate("ann/one", 5).unwrap()["stars"], 5);
    let seen = lock(&e.api.seen).clone();
    let put = seen.iter().position(|s| s.starts_with("PUT ") && s.ends_with("/mods/ann/one/playtime")).expect("minutes sent");
    let post = seen.iter().position(|s| s.starts_with("POST ") && s.ends_with("/mods/ann/one/ratings")).expect("rating sent");
    assert!(put < post, "{seen:?}");
}

#[test]
fn workshop_builds_validated_packs_and_requires_sign_in() {
    let e = Env::new();
    let folder = e.scratch.path().join("proj");
    std::fs::create_dir_all(folder.join("bin")).unwrap();
    std::fs::write(folder.join("bin/x.dll"), b"dll").unwrap();
    let scan = e.b.workshop_scan_folder(folder.to_str().unwrap()).unwrap();
    assert_eq!(scan.files, ["bin/x.dll"]);
    let mut manifest = PackFolder::new("ann/proj", "0.1.0").file("bin/x.dll", b"").place("bin/x.dll", Some("game:/horizon/x.dll")).manifest();
    let built = e.b.workshop_build_pack(folder.to_str().unwrap(), &manifest, &[]).unwrap();
    let again = e.b.workshop_build_pack(folder.to_str().unwrap(), &manifest, &[]).unwrap();
    assert_eq!((built.sha256.clone(), built.file_count), (again.sha256, 2), "builds are reproducible");
    assert!(built.path.ends_with("proj-0.1.0.hzpack") && PathBuf::from(&built.path).starts_with(&e.b.dirs.builds));
    // a pack.json written by hand that says the same keeps its bytes
    let by_hand = format!("{}\n\n", serde_json::to_string(&manifest).unwrap());
    std::fs::write(folder.join("pack.json"), &by_hand).unwrap();
    e.b.workshop_build_pack(folder.to_str().unwrap(), &manifest, &[]).unwrap();
    assert_eq!(std::fs::read_to_string(folder.join("pack.json")).unwrap(), by_hand);

    manifest["ident"] = json!("NOT VALID");
    assert!(e.b.workshop_build_pack(folder.to_str().unwrap(), &manifest, &[]).is_err());

    let req = super::dto::PublishRequest { project_id: "ann/proj".into(), pack_path: built.path, channel: "release".into(), changelog: String::new(), repo: None, commit: None };
    let err = e.b.workshop_publish(&req).unwrap_err();
    assert!(err.message.contains("Sign in"), "{err}");
    assert!(e.b.workshop_create_project("Proj", "ann/proj", false).is_err());
    // starting a browser sign-in alone does not sign anyone in
    assert!(matches!(e.b.account_sign_in().unwrap(), super::dto::Account::Guest));
    assert_eq!(e.b.workshop_projects().unwrap().len(), 0);
}

#[test]
fn importing_a_repository_scans_its_files_without_git_history() {
    let e = Env::new();
    let src = e.scratch.path().join("repo");
    std::fs::create_dir_all(src.join("bin")).unwrap();
    std::fs::write(src.join("bin/x.dll"), b"dll").unwrap();
    std::fs::write(src.join("README.md"), b"hi").unwrap();
    let git = |args: &[&str]| assert!(std::process::Command::new("git").current_dir(&src).args(args).status().unwrap().success(), "git {args:?}");
    git(&["init", "-q"]);
    git(&["add", "."]);
    git(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "x"]);
    let url = url::Url::from_file_path(&src).unwrap();
    let scan = e.b.import_from(url.as_str(), "demo").unwrap();
    assert_eq!(scan.files, ["README.md", "bin/x.dll"], "no .git files in the pack");
    assert!(!e.b.dirs.imports.join("demo/.git").exists());
    // importing again replaces the folder instead of failing on the existing one
    assert!(e.b.import_from(url.as_str(), "demo").is_ok());
    // a failed clone leaves nothing behind and explains itself
    let err = e.b.import_from("file:///no/such/repo", "gone").unwrap_err();
    assert!(err.message.contains("Could not import"), "{err}");
    assert!(!e.b.dirs.imports.join("gone").exists());
}

/// Needs Radicle installed and a repository id in HZ_TEST_RID (see the PR); run with --ignored.
#[test]
#[ignore]
fn importing_from_radicle_works() {
    let rid = std::env::var("HZ_TEST_RID").expect("set HZ_TEST_RID to a rad:z... repository you have");
    let e = Env::new();
    let (remote, name) = super::workshop::parse_repo(&rid).unwrap();
    let scan = e.b.import_from(&remote, &name).unwrap();
    assert!(!scan.files.is_empty() && scan.files.iter().all(|f| !f.starts_with(".git")), "{:?}", scan.files);
}

#[test]
fn files_the_creator_leaves_out_stay_out_of_the_built_pack() {
    let e = Env::new();
    let folder = e.scratch.path().join("mod");
    std::fs::create_dir_all(folder.join("assets")).unwrap();
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::write(folder.join("assets/a.cfg"), "a").unwrap();
    std::fs::write(folder.join("src/main.rs"), "fn main() {}").unwrap();
    std::fs::write(folder.join("README.md"), "x").unwrap();
    let manifest = json!({"ident": "ann/one", "title": "One", "rev": "1.0.0", "blurb": "By Ann. Does a thing.", "credits": [{"who": "Ann", "role": "author"}], "licence": "MIT", "class": "asset", "topics": [],
        "target": {"game": "horizon", "builds": ["1.0"]}, "place": [{"src": "assets/", "dest": "game:/horizon/one/"}]});
    let all = e.b.workshop_build_pack(folder.to_str().unwrap(), &manifest, &[]).unwrap();
    assert_eq!(all.file_count, 4);
    let kept = e.b.workshop_build_pack(folder.to_str().unwrap(), &manifest, &["src/".into(), "README.md".into()]).unwrap();
    assert_eq!(kept.file_count, 2, "pack.json and the one asset");
    assert!(kept.size < all.size);
    assert!(e.b.workshop_build_pack(folder.to_str().unwrap(), &manifest, &["assets/".into()]).is_err(), "nothing would be left for the place rule");
}

#[test]
#[ignore]
fn defender_scans_a_harmless_file_and_refuses_a_folder() {
    let e = Env::new();
    let f = e.scratch.path().join("note.txt");
    std::fs::write(&f, "hello").unwrap();
    assert!(e.b.defender_scan(f.to_str().unwrap()).unwrap().clean);
    assert!(e.b.defender_scan(e.scratch.path().to_str().unwrap()).is_err());
}

#[test]
fn a_project_id_is_listed_once_even_when_it_was_created_again_or_saved_twice() {
    let e = Env::new();
    for (k, v) in [("account.token", "tok"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    e.api.on("creator/projects", Ok(json!({"id": "1", "ident": "ann/test"}).to_string()));
    e.b.workshop_create_project("test", "ann/test", false).unwrap();
    assert!(e.b.workshop_create_project("test", "ann/test", false).is_err(), "the same id twice is refused");
    // what an older version may already have written
    e.b.set_kv("workshop.projects", &json!([{"ident": "ann/test", "title": "test", "folder": null}, {"ident": "ann/test", "title": "test", "folder": null}]).to_string()).unwrap();
    e.api.on("creator/projects", Ok(json!({"items": [{"ident": "ann/test", "title": "test", "versions": []}]}).to_string()));
    assert_eq!(e.b.workshop_projects().unwrap().iter().filter(|p| p.ident == "ann/test").count(), 1);
    e.api.on("creator/projects", Err(crate::error::offline("down")));
    assert_eq!(e.b.workshop_projects().unwrap().iter().filter(|p| p.ident == "ann/test").count(), 1, "also from the local list alone");
}

#[test]
fn removing_a_verified_repository_asks_the_server_and_returns_the_new_status() {
    let e = Env::new();
    for (k, v) in [("account.token", "tok"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    e.api.on("creator/repos", Ok(String::new()));
    e.api.on("creator/request", Ok(json!({ "role": "creator", "repos": [{ "kind": "github", "ref": "ann/weather", "as": "ann" }], "request": null }).to_string()));
    let status = e.b.workshop_remove_repo(" ann/maps ").unwrap();
    assert_eq!(status["repos"][0]["ref"], "ann/weather");
    assert!(lock(&e.api.seen).iter().any(|s| s.starts_with("DELETE ") && s.ends_with("creator/repos")));
    assert!(e.b.workshop_remove_repo("  ").is_err(), "nothing to remove");
}

#[test]
fn signing_out_everywhere_asks_the_server_first_and_stays_signed_in_when_it_cannot() {
    let e = Env::new();
    for (k, v) in [("account.token", "tok"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    e.api.on("me/sessions/revoke", Err(crate::error::offline("down")));
    assert!(e.b.account_sign_out_everywhere().is_err());
    assert!(e.b.token().is_some(), "the other sessions are still open, so this one is kept");
    e.api.on("me/sessions/revoke", Ok(String::new()));
    assert!(matches!(e.b.account_sign_out_everywhere().unwrap(), super::dto::Account::Guest));
    assert!(e.b.token().is_none());
    assert!(lock(&e.api.seen).iter().any(|s| s.starts_with("POST ") && s.ends_with("me/sessions/revoke")));
}

#[test]
fn a_project_the_server_no_longer_has_is_not_listed_but_offline_keeps_it() {
    let e = Env::new();
    for (k, v) in [("account.token", "tok"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    // "ann/gone" was on the server once (an entry from before projects stayed local until sent); "ann/new" never was
    e.b.set_kv("workshop.projects", &json!([{"ident": "ann/gone", "title": "Gone", "folder": null}]).to_string()).unwrap();
    e.b.workshop_create_project("New", "ann/new", false).unwrap();
    e.api.on("creator/projects", Ok(json!({"items": [{"ident": "ann/kept", "title": "Kept", "versions": []}]}).to_string()));
    let shown: Vec<String> = e.b.workshop_projects().unwrap().iter().map(|p| p.ident.clone()).collect();
    assert!(shown.contains(&"ann/kept".to_owned()) && shown.contains(&"ann/new".to_owned()), "kept: on the server, and new: only here");
    assert!(!shown.contains(&"ann/gone".to_owned()), "deleted on the server: not shown");
    e.api.on("creator/projects", Err(crate::error::invalid("offline")));
    assert!(e.b.workshop_projects().unwrap().iter().any(|p| p.ident == "ann/gone"), "no answer from the server: keep what is known");
}

#[test]
fn signed_in_creator_publishes_and_sees_review_status() {
    let e = Env::new();
    for (k, v) in [("account.token", "tok"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    assert!(matches!(e.b.account_get(), super::dto::Account::Member { .. }));
    e.api.on("creator/projects", Ok(json!({"id": "1", "ident": "ann/proj"}).to_string()));
    e.b.workshop_create_project("Proj", "ann/proj", false).unwrap();
    assert!(e.b.workshop_create_project("Other", "bob/proj", false).is_err(), "ids must start with your handle");

    let pack = e.pack(PackFolder::new("ann/proj", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/f")), "proj.hzpack");
    let listing = json!({"items": [{"ident": "ann/proj", "title": "Proj", "versions": [{"rev": "1.0.0", "channel": "release", "status": "in_review", "createdAt": "2026-12-01T00:00:00Z"}]}]});
    e.api.on("creator/projects", Ok(listing.to_string()));
    let req = super::dto::PublishRequest { project_id: "ann/proj".into(), pack_path: pack.display().to_string(), channel: "beta".into(), changelog: "first & best".into(), repo: None, commit: None };
    let p = e.b.workshop_publish(&req).unwrap();
    assert_eq!(p.versions[0].status, WorkshopStatus::InReview);
    assert!(lock(&e.api.seen).iter().any(|s| s.contains("channel=beta&changelog=first+%26+best")));
    assert!(!e.events("workshop").is_empty());

    let wrong = e.pack(PackFolder::new("ann/else", "1.0.0"), "else.hzpack");
    assert!(e.b.workshop_publish(&super::dto::PublishRequest { pack_path: wrong.display().to_string(), ..req.clone() }).is_err());
    assert!(e.b.workshop_publish(&super::dto::PublishRequest { channel: "nightly".into(), ..req }).is_err());
}

#[test]
fn age_comes_from_the_server_and_the_birth_month_is_checked_before_it_is_sent() {
    let e = Env::new();
    assert_eq!(e.b.account_age().unwrap(), json!({"adult": false, "birthSet": true}), "guests are not asked");
    for (k, v) in [("account.token", "tok"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    e.api.on("me/birth", Ok(json!({"adult": true}).to_string()));
    e.api.on("me", Ok(json!({"handle": "ann", "adult": true, "birthSet": true, "role": "user"}).to_string()));
    assert_eq!(e.b.account_set_birth(1990, 5).unwrap(), json!({"adult": true, "birthSet": true}));
    assert!(e.b.account_set_birth(1800, 5).is_err());
    assert!(e.b.account_set_birth(1990, 13).is_err());
    assert!(lock(&e.api.seen).iter().any(|s| s.contains("me/birth")));
    assert!(e.b.workshop_mark_adult("bob/proj").is_err(), "only your own mods");
}

#[test]
fn hiding_and_showing_a_mod_ask_the_server_and_only_work_on_your_own() {
    let e = Env::new();
    for (k, v) in [("account.token", "tok"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    e.api.on("creator/projects/tide/hide", Ok(json!({"ident": "ann/tide", "hidden": true}).to_string()));
    e.api.on("creator/projects/tide/unhide", Ok(json!({"ident": "ann/tide", "hidden": false}).to_string()));
    e.b.workshop_set_hidden("ann/tide", true).unwrap();
    e.b.workshop_set_hidden("ann/tide", false).unwrap();
    let seen = lock(&e.api.seen).clone();
    assert!(seen.iter().any(|s| s.contains("POST") && s.ends_with("creator/projects/tide/hide")));
    assert!(seen.iter().any(|s| s.contains("POST") && s.ends_with("creator/projects/tide/unhide")));
    assert!(e.b.workshop_set_hidden("bob/tide", true).is_err(), "only your own mods");
}

#[test]
fn deleting_a_mod_asks_the_server_and_only_works_on_your_own() {
    let e = Env::new();
    for (k, v) in [("account.token", "tok"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    e.api.on("creator/projects/tide", Ok(json!({"ident": "ann/tide", "deleted": true}).to_string()));
    assert!(!e.b.workshop_delete_project("ann/tide", "").unwrap(), "deleted, nothing is waiting");
    assert!(lock(&e.api.seen).iter().any(|s| s.contains("creator/projects/tide")));
    assert!(e.b.workshop_delete_project("bob/tide", "").is_err(), "only your own mods");
}

#[test]
fn a_released_mod_waits_for_a_moderator_and_the_request_can_be_taken_back() {
    let e = Env::new();
    for (k, v) in [("account.token", "tok"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    e.api.on("creator/projects/tide?reason=I+am+leaving+%26+done", Ok(json!({"ident": "ann/tide", "deleted": false, "pending": true}).to_string()));
    assert!(e.b.workshop_delete_project("ann/tide", " I am leaving & done ").unwrap());
    assert!(e.b.workshop_delete_project("ann/tide", &"x".repeat(501)).is_err());
    let version = json!({"rev": "1.0.0", "channel": "stable", "status": "yanked", "createdAt": "2026-12-01T00:00:00Z", "publishedAt": "2026-12-02T00:00:00Z"});
    let list = |deletion: serde_json::Value| Ok(json!({"items": [{"ident": "ann/tide", "title": "Tide", "deletion": deletion, "versions": [version.clone()]}]}).to_string());
    e.api.on("creator/projects", list(json!({"status": "requested", "at": "2026-12-21T00:00:00Z", "message": ""})));
    let p = e.b.workshop_projects().unwrap().remove(0);
    assert!(p.released, "a withdrawn release still counts");
    assert_eq!(p.deletion.unwrap().status, "requested");
    e.api.on("creator/projects/tide/deletion", Ok("{}".into()));
    e.b.workshop_keep_project("ann/tide").unwrap();
    assert!(lock(&e.api.seen).iter().any(|s| s.starts_with("DELETE ") && s.ends_with("creator/projects/tide/deletion")));
    e.api.on("creator/projects", list(serde_json::Value::Null));
    let p = e.b.workshop_projects().unwrap().remove(0);
    assert!(p.released && p.deletion.is_none());
    let old = json!({"items": [{"ident": "ann/tide", "title": "Tide", "versions": [version.clone()]}]});
    e.api.on("creator/projects", Ok(old.to_string()));
    assert!(!e.b.workshop_projects().unwrap()[0].released, "a server without reviewed deletions deletes at once: the app says so");
}

#[test]
fn a_local_repository_is_recognised_its_images_listed_and_the_pack_saved_into_it() {
    let e = Env::new();
    let root = e.scratch.path().join("repo");
    let folder = root.join("mods/tide");
    std::fs::create_dir_all(folder.join("bin")).unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::write(root.join(".git/config"), "[core]\n\tbare = false\n[remote \"upstream\"]\n\turl = https://example.com/x/y.git\n[remote \"origin\"]\n\turl = git@github.com:Ann/Tide-Lines.git\n").unwrap();
    std::fs::write(folder.join("bin/x.dll"), b"dll").unwrap();
    let png = [&b"\x89PNG\r\n\x1a\n"[..], &[0u8; 8][..]].concat();
    std::fs::write(folder.join("shot.png"), &png).unwrap();
    std::fs::write(folder.join("fake.jpg"), b"not an image").unwrap();
    std::fs::write(folder.join("old.hzpack"), b"zip").unwrap();

    let scan = e.b.workshop_scan_folder(folder.to_str().unwrap()).unwrap();
    assert_eq!(scan.files, ["bin/x.dll", "fake.jpg", "shot.png"], "history and earlier packs are not content");
    let repo = scan.repo.expect("origin is on GitHub");
    assert_eq!((repo.kind.as_str(), repo.name.as_str(), repo.prefix.as_str()), ("github", "Ann/Tide-Lines", "mods/tide/"));
    assert_eq!(scan.images.iter().map(|i| i.path.as_str()).collect::<Vec<_>>(), ["fake.jpg", "shot.png"]);

    let f = folder.to_str().unwrap();
    assert_eq!(e.b.workshop_image(f, "shot.png").unwrap()["mime"], "image/png");
    assert!(e.b.workshop_image(f, "fake.jpg").is_err(), "the first bytes decide, not the name");
    assert!(e.b.workshop_image(f, "../x.png").is_err() && e.b.workshop_image(f, "bin/x.dll").is_err());

    let manifest = PackFolder::new("ann/tide", "1.0.0").file("bin/x.dll", b"").place("bin/x.dll", Some("game:/horizon/x.dll")).manifest();
    let built = e.b.workshop_build_pack(f, &manifest, &[]).unwrap();
    assert_eq!(built.repo_path.as_deref(), Some("packs/tide-1.0.0.hzpack"));
    assert!(root.join("packs/tide-1.0.0.hzpack").is_file());
    let again = e.b.workshop_build_pack(f, &manifest, &[]).unwrap();
    assert_eq!(built.sha256, again.sha256, "a pack saved earlier does not change the next one");
    assert!(super::workshop::remote_ref("rad://z3gqcJUoA1n9HaHKufZs5FCSGazv5/z6MkAbc").is_some_and(|(k, n)| k == "radicle" && n == "rad:z3gqcJUoA1n9HaHKufZs5FCSGazv5"));
    assert!(super::workshop::remote_ref("https://bitbucket.org/a/b.git").is_none());
}

#[test]
fn recent_commit_subjects_help_with_the_changelog() {
    let e = Env::new();
    let repo = e.scratch.path().join("log-repo");
    std::fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| std::process::Command::new("git").arg("-C").arg(&repo).args(["-c", "user.name=t", "-c", "user.email=t@example.com"]).args(args).output().ok().filter(|o| o.status.success());
    if git(&["init", "-q"]).is_none() {
        return; // no git on this machine: nothing to test
    }
    for subject in ["First thing", "Second thing"] {
        std::fs::write(repo.join("f.txt"), subject).unwrap();
        git(&["add", "."]).unwrap();
        git(&["commit", "-q", "-m", subject]).unwrap();
    }
    assert_eq!(e.b.workshop_recent_commits(repo.to_str().unwrap()).unwrap(), ["Second thing", "First thing"]);
    assert!(e.b.workshop_recent_commits(e.scratch.path().to_str().unwrap()).unwrap().is_empty(), "not a repository: nothing, no error");
}

#[test]
fn only_pushed_commits_are_offered_to_publish_from() {
    let e = Env::new();
    let remote = e.scratch.path().join("remote.git").to_str().unwrap().replace('\\', "/"); // as people write it
    let repo = e.scratch.path().join("pushed-repo");
    std::fs::create_dir_all(&repo).unwrap();
    let git = |dir: &std::path::Path, args: &[&str]| std::process::Command::new("git").arg("-C").arg(dir).args(["-c", "user.name=t", "-c", "user.email=t@example.com"]).args(args).output().ok().filter(|o| o.status.success());
    if git(e.scratch.path(), &["init", "-q", "--bare", &remote]).is_none() {
        return; // no git on this machine: nothing to test
    }
    git(&repo, &["init", "-q", "-b", "main"]).unwrap();
    std::fs::write(repo.join("f.txt"), "one").unwrap();
    git(&repo, &["add", "."]).unwrap();
    git(&repo, &["commit", "-q", "-m", "Pack 1.0.0"]).unwrap();
    git(&repo, &["remote", "add", "origin", &remote]).unwrap();
    git(&repo, &["push", "-q", "-u", "origin", "main"]).unwrap();
    std::fs::write(repo.join("f.txt"), "two").unwrap();
    git(&repo, &["commit", "-q", "-am", "Not pushed yet"]).unwrap();
    let commits = e.b.workshop_pushed_commits(repo.to_str().unwrap()).unwrap();
    assert_eq!(commits.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(), ["Pack 1.0.0"]);
    assert_eq!(commits[0].sha.len(), 40);
    assert!(e.b.workshop_pushed_commits(e.scratch.path().to_str().unwrap()).unwrap().is_empty(), "not a repository: nothing, no error");
}

#[test]
fn an_imported_repository_is_never_handed_to_git() {
    let e = Env::new();
    // what an import leaves behind is someone else's files: even a whole repository there is not read
    let dir = e.b.dirs.imports.join("theirs");
    std::fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| std::process::Command::new("git").arg("-C").arg(&dir).args(["-c", "user.name=t", "-c", "user.email=t@example.com"]).args(args).output().ok().filter(|o| o.status.success());
    if git(&["init", "-q"]).is_none() {
        return; // no git on this machine: nothing to test
    }
    std::fs::write(dir.join("f.txt"), "x").unwrap();
    git(&["add", "."]).unwrap();
    git(&["commit", "-q", "-m", "Theirs"]).unwrap();
    assert!(e.b.workshop_recent_commits(dir.to_str().unwrap()).unwrap().is_empty());
    assert!(e.b.workshop_pushed_commits(dir.to_str().unwrap()).unwrap().is_empty());
    assert!(e.b.workshop_scan_folder(dir.to_str().unwrap()).unwrap().repo.is_none());
}

#[test]
fn withdrawing_sends_checked_names_and_a_reason() {
    let e = Env::new();
    for (k, v) in [("account.token", "tok"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    e.api.on("creator/projects/", Ok("{}".to_owned()));
    e.b.workshop_withdraw_version("ann/tide", "1.2.0-beta.1", "  crashes on load ").unwrap();
    assert!(lock(&e.api.seen).iter().any(|s| s.starts_with("PATCH ") && s.ends_with("creator/projects/tide/versions/1.2.0-beta.1")));
    assert_eq!(serde_json::from_str::<Value>(lock(&e.api.bodies).last().unwrap()).unwrap(), json!({"action": "yank", "reason": "crashes on load"}));
    assert!(e.b.workshop_withdraw_version("bob/tide", "1.0.0", "crashes on load").is_err(), "only your own mods");
    assert!(e.b.workshop_withdraw_version("ann/tide", "../1", "crashes on load").is_err(), "the version is checked");
    assert!(e.b.workshop_withdraw_version("ann/tide", "1.0.0", "x").is_err(), "a reason is needed");

}

#[test]
fn a_session_the_server_no_longer_accepts_signs_the_account_out() {
    let e = Env::new();
    for (k, v) in [("account.token", "old"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    e.api.on("creator/request", Err(crate::error::invalid("invalid or expired token Sign in and try again.")));
    assert!(e.b.workshop_creator_status().is_err());
    assert!(matches!(e.b.account_get(), super::dto::Account::Guest));
    assert!(!e.events("account").is_empty());
}

#[test]
fn a_port_that_is_not_installed_is_forgotten_instead_of_reported() {
    let e = Env::new();
    let url = "https://github.com/ann/port";
    e.api.on("api.github.com/repos/ann/port/commits", Ok(r#"[{"sha":"aaa111"}]"#.into()));
    e.b.ports_follow("Ann Port", url).unwrap();
    e.api.on("api.github.com/repos/ann/port/commits", Ok(r#"[{"sha":"bbb222"}]"#.into()));
    assert!(e.b.ports_check().is_empty(), "nothing is installed, so there is nothing to update");
    assert!(e.b.ports_followed().is_empty());
}

#[test]
fn a_copy_the_person_installed_themselves_is_used_in_place_and_left_alone() {
    let e = Env::new();
    let url = "https://github.com/ann/port";
    let dir = e.root.join("mine");
    std::fs::create_dir_all(dir.join("shaders")).unwrap();
    std::fs::write(dir.join("Port.exe"), b"x").unwrap();
    std::fs::write(dir.join("shaders/cache.bin"), b"keep").unwrap();
    assert!(e.b.ports_use_existing("Ann Port", url, "relative/dir").is_err());
    assert!(e.b.ports_use_existing("Ann Port", "https://evil.example/a/b", &dir.display().to_string()).is_err());
    e.api.on("api.github.com/repos/ann/port/commits", Ok(r#"[{"sha":"aaa111"}]"#.into()));
    let done = e.b.ports_use_existing("Ann Port", url, &dir.display().to_string()).unwrap();
    assert!(done.launcher.exe.ends_with("Port.exe"));
    let listed = e.b.ports_installed();
    assert_eq!(listed.len(), 1);
    assert!(listed[0].keeps_files, "it stays where the person keeps it");
    assert_eq!(e.b.ports_followed().len(), 1);
    // taking it off forgets it and deletes nothing
    e.b.ports_uninstall(&listed[0].id, true).unwrap();
    assert!(dir.join("shaders/cache.bin").is_file() && dir.join("Port.exe").is_file());
    assert!(e.b.ports_followed().is_empty(), "no longer followed once taken off");
}

#[test]
fn a_pack_over_75_mib_is_refused_when_it_is_built_and_says_how_big_it_is() {
    assert!(super::workshop::check_pack_size(75 * 1024 * 1024).is_ok());
    let e = super::workshop::check_pack_size(75 * 1024 * 1024 + 1).unwrap_err();
    assert!(crate::error::user_message(&e).contains("76 MiB"));
}

#[test]
fn a_project_never_sent_to_review_stays_on_this_computer_until_its_first_version_goes() {
    let e = Env::new();
    for (k, v) in [("account.token", "tok"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    e.api.on("creator/projects", Err(crate::error::offline("down"))); // the list is not asked, so what is known here decides
    e.b.workshop_create_project("Tide", "ann/tide", false).unwrap();
    e.b.workshop_mark_adult("ann/tide").unwrap();
    e.b.workshop_set_description("ann/tide", "  Long text.  ").unwrap();
    assert!(e.b.workshop_set_hidden("ann/tide", true).is_err(), "nothing on the site to hide");
    assert!(e.b.workshop_set_gallery("ann/tide", &["a.png".to_owned()], None, &[]).is_err(), "screenshots wait for the first version");
    assert_eq!(e.b.workshop_gallery("ann/tide").unwrap()["items"], json!([]));
    assert!(e.b.workshop_projects().unwrap().iter().any(|p| p.ident == "ann/tide" && p.adult));
    assert!(lock(&e.api.seen).iter().all(|s| !s.starts_with("POST ") && !s.starts_with("PATCH ") && !s.starts_with("DELETE ")), "nothing was sent to the server: {:?}", lock(&e.api.seen));

    // the first version creates it there, with what was chosen so far
    e.api.on("creator/projects/tide/versions/from-repo", Ok(json!({"rev": "1.0.0"}).to_string()));
    let req = super::dto::PublishRequest { project_id: "ann/tide".into(), pack_path: "packs/tide-1.0.0.hzpack".into(), channel: "release".into(), changelog: "first".into(), repo: None, commit: None };
    e.b.workshop_publish_repo(&req).unwrap();
    let sent = lock(&e.api.bodies).iter().find(|b| b.contains("packs/tide-1.0.0.hzpack")).cloned().unwrap_or_default();
    assert!(sent.contains("\"nsfw\":true") && sent.contains("Long text."), "{sent}");
    // from now on the server owns it: hiding goes there
    e.api.on("creator/projects/tide/hide", Ok(json!({}).to_string()));
    e.b.workshop_set_hidden("ann/tide", true).unwrap();
}

#[test]
fn deleting_a_project_never_sent_removes_it_at_once_without_asking_the_server() {
    let e = Env::new();
    for (k, v) in [("account.token", "tok"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    e.api.on("creator/projects", Ok(json!({"items": []}).to_string()));
    e.b.workshop_create_project("Tide", "ann/tide", false).unwrap();
    assert!(!e.b.workshop_delete_project("ann/tide", "").unwrap());
    assert!(e.b.workshop_projects().unwrap().is_empty());
    assert!(lock(&e.api.seen).iter().all(|s| !s.starts_with("DELETE ")));
}

mod account_links;
mod keyring;

#[test]
fn a_session_ended_elsewhere_or_needing_a_passkey_also_signs_the_account_out() {
    for msg in ["this session was ended, sign in again", "this account needs a new sign-in with a passkey"] {
        let e = Env::new();
        for (k, v) in [("account.token", "old"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
            e.b.set_kv(k, v).unwrap();
        }
        e.api.on("me/security", Err(crate::error::invalid(msg)));
        assert!(e.b.account_security().is_err());
        assert!(matches!(e.b.account_get(), super::dto::Account::Guest), "{msg}");
    }
}

#[test]
fn security_ends_other_sign_ins_and_asks_for_a_confirm_code() {
    let e = Env::new();
    for (k, v) in [("account.token", "tok"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    e.api.on("me/security", Ok(json!({"level": "maximum", "passkeys": [], "sessions": []}).to_string()));
    assert_eq!(e.b.account_security().unwrap()["level"], "maximum");
    e.api.on("me/sessions/abc-123", Ok(String::new()));
    e.b.account_end_session("abc-123").unwrap();
    assert!(lock(&e.api.seen).iter().any(|s| s.contains("DELETE") && s.ends_with("me/sessions/abc-123")));
    for bad in ["", "../x", "a/b", "a b", &"x".repeat(65)] {
        assert!(e.b.account_end_session(bad).is_err(), "{bad:?}");
    }
    e.api.on("me/stepup/begin", Ok(json!({"code": "one-time", "match": "12 34"}).to_string()));
    let c = e.b.account_confirm_code().unwrap();
    assert_eq!((c.code.as_str(), c.match_number.as_deref()), ("one-time", Some("12 34")));
    assert_eq!(serde_json::to_value(&c).unwrap(), json!({"code": "one-time", "match": "12 34"}));
    // an older server sends no number, and one that is not a short number is not shown
    e.api.on("me/stepup/begin", Ok(json!({"code": "one-time"}).to_string()));
    assert_eq!(e.b.account_confirm_code().unwrap().match_number, None);
    e.api.on("me/stepup/begin", Ok(json!({"code": "one-time", "match": "<b>go to evil.example</b>"}).to_string()));
    assert_eq!(e.b.account_confirm_code().unwrap().match_number, None);
    e.api.on("me/stepup/begin", Ok(json!({"nope": 1}).to_string()));
    assert!(e.b.account_confirm_code().is_err());
}

mod code_updates;

#[test]
fn updates_only_offer_compatible_newer_versions() {
    let e = Env::new();
    let pack = e.pack(PackFolder::new("ann/one", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/f")), "u1.hzpack");
serve_index(&e, 1, json!([{"ident": "ann/one", "releases": [release(&e, "1.0.0", &pack), release(&e, "2.0.0", &pack)]}]), LIVE);
    e.b.index_refresh().unwrap();
        ticket_for(&e, "ann/one", "1.0.0", &pack);
    e.b.catalog_install("ann/one", Some("1.0.0")).unwrap();
    wait_until("install", || e.b.transfers_list().iter().all(|t| t.state == TransferState::Done));
    let detail = json!({"versions": [{"rev": "2.0.0", "status": "published", "builds": ["9.9"]}]});
    e.api.on("mods/ann/one", Ok(detail.to_string()));
    let r = e.b.updates_check().unwrap();
    assert_eq!((r.mods.len(), r.mods[0].to.as_str(), r.mods[0].compatible), (1, "2.0.0", false));
    assert!(e.b.updates_apply_mod("ann/one").is_err(), "never to an incompatible build");
    e.b.updates_set_policy("ann/one", super::dto::UpdatePolicy::Auto).unwrap();
    assert_eq!(e.b.updates_check().unwrap().mods[0].policy, super::dto::UpdatePolicy::Auto);
}

#[test]
fn startup_recovery_leaves_a_complete_apply_alone() {
    let e = Env::new();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    let Env { root, game, scratch, rec, api, http, procs, spawner, b, .. } = e;
    wait_until("background threads", || Arc::strong_count(&b) == 1);
    drop(b);
    let b = open(&root, scratch.path(), &rec, &api, &http, &procs, &spawner);
    assert!(game.join("horizon/a.cfg").exists());
    assert!(b.vault().notices(false).unwrap().iter().all(|n| n.kind != "recovery"));
}

// Windows only: it needs a real exe with an icon, and icons are read on Windows only.
#[cfg(windows)]
#[test]
fn picking_a_game_folder_adds_it_with_its_icon() {
    let e = Env::new();
    let empty = e.scratch.path().join("nothing");
    std::fs::create_dir_all(&empty).unwrap();
    assert!(e.b.add_game_folder(empty.to_str().unwrap()).is_err(), "a folder without the game exe is refused");

    let mine = e.scratch.path().join("mine");
    std::fs::create_dir_all(&mine).unwrap();
    // A real executable so the icon can be read; any Windows exe with an icon will do.
    std::fs::copy(r"C:\Windows\System32\notepad.exe", mine.join("Game.exe")).unwrap();
    let s = e.b.add_game_folder(mine.to_str().unwrap()).unwrap();
    let active = s.installs.iter().find(|i| Some(&i.id) == s.active_id.as_ref()).unwrap();
    assert_eq!(active.store, "manual");
    assert!(active.icon.as_deref().is_some_and(|i| i.starts_with("data:image/png;base64,")), "icon is shown right away");

    let again = e.b.rescan().unwrap();
    assert!(again.installs.iter().any(|i| i.store == "manual"), "the choice survives a rescan");
}

#[test]
fn picking_the_game_exe_itself_works_like_its_folder() {
    let e = Env::new();
    let dir = e.scratch.path().join("byfile");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Game.exe"), b"exe").unwrap();
    let s = e.b.add_game_folder(dir.join("Game.exe").to_str().unwrap()).unwrap();
    assert!(s.installs.iter().any(|i| i.store == "manual" && std::path::Path::new(&i.path) == dir));
}

#[test]
fn the_game_exe_can_have_any_name() {
    let e = Env::new();
    let dir = e.scratch.path().join("odd");
    std::fs::create_dir_all(&dir).unwrap();
    // a renamed exe passes by its size and the publisher's name in it, like in a picked folder
    let mut bytes = vec![0u8; 51 << 20];
    bytes[..2].copy_from_slice(b"MZ");
    bytes[1000..1008].copy_from_slice(&[0x52, 0x6f, 0x63, 0x6b, 0x73, 0x74, 0x61, 0x72]);
    std::fs::write(dir.join("Game-Shipping.exe"), bytes).unwrap();
    std::fs::write(dir.join("notes.txt"), b"x").unwrap();
    assert!(e.b.add_game_folder(dir.join("notes.txt").to_str().unwrap()).is_err(), "only an .exe file is accepted");
    let s = e.b.add_game_folder(dir.join("Game-Shipping.exe").to_str().unwrap()).unwrap();
    let active = s.installs.iter().find(|i| Some(&i.id) == s.active_id.as_ref()).unwrap();
    assert_eq!(std::path::Path::new(&active.path), dir);
    assert!(e.b.rescan().unwrap().installs.iter().any(|i| i.store == "manual"), "kept after rescan despite the non-default name");
}

#[test]
fn picking_the_game_folder_finds_the_exe_and_banner_by_content() {
    use std::io::Write;
    let e = Env::new();
    let dir = e.scratch.path().join("gra");
    std::fs::create_dir_all(&dir).unwrap();
    // A renamed exe: right size and header, name unknown to us; its bytes carry the publisher marker.
    let mut f = std::fs::File::create(dir.join("whatever_the_player_called_it.exe")).unwrap();
    f.write_all(b"MZ").unwrap();
    f.set_len(51 << 20).unwrap();
    use std::io::{Seek, SeekFrom};
    f.seek(SeekFrom::Start((51 << 20) - 64)).unwrap();
    f.write_all(&[0x52, 0x6f, 0x63, 0x6b, 0x73, 0x74, 0x61, 0x72]).unwrap();
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
    png.extend(1920u32.to_be_bytes());
    png.extend(1080u32.to_be_bytes());
    std::fs::write(dir.join("renamed_splash.png"), &png).unwrap();
    let s = e.b.add_game_folder(dir.to_str().unwrap()).unwrap();
    let active = s.installs.iter().find(|i| Some(&i.id) == s.active_id.as_ref()).unwrap();
    assert_eq!(std::path::Path::new(&active.path), dir);
    assert!(e.b.game_hero().unwrap().starts_with("data:image/png;base64,"));
    std::fs::rename(dir.join("whatever_the_player_called_it.exe"), dir.join("renamed_again.exe")).unwrap();
    assert!(e.b.rescan().unwrap().installs.iter().any(|i| i.store == "manual"), "a rename after picking is recovered by bytes");
    let empty = e.scratch.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    assert!(e.b.add_game_folder(empty.to_str().unwrap()).is_err());
}

#[test]
fn demo_mods_are_added_once() {
    let e = Env::new();
    assert_eq!(e.b.demo_seed().unwrap(), 8);
    assert_eq!(e.b.library_list().unwrap().len(), 8);
    assert_eq!(e.b.demo_seed().unwrap(), 0, "running it again adds nothing");
}

#[test]
fn browser_sign_in_only_accepts_the_link_this_installation_started() {
    let e = Env::new();
    assert!(e.b.account_complete_sign_in("code", "whatever").is_err(), "nothing was started");
    e.b.account_sign_in().unwrap();
    let pending = e.b.kv("auth.state").unwrap();
    let (state, verifier) = (pending.split(' ').next().unwrap().to_owned(), pending.split(' ').nth(2).unwrap().to_owned());
    assert!(state.len() >= 16);
    // PKCE: the verifier is 32 random bytes as base64url, kept here; the exchange sends it, the browser only saw its hash
    assert_eq!(verifier.len(), 43);
    assert!(verifier.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'), "{verifier}");
    assert!(e.b.account_complete_sign_in("code", "someone-elses-state").is_err());
    e.api.on("auth/exchange", Ok(json!({"token": "tok", "user": {"handle": "ann"}}).to_string()));
    let account = e.b.account_complete_sign_in("code", &state).unwrap();
    assert!(matches!(account, super::dto::Account::Member { ref handle, .. } if handle == "ann"));
    let sent: serde_json::Value = serde_json::from_str(lock(&e.api.bodies).last().unwrap()).unwrap();
    assert_eq!(sent, json!({ "code": "code", "state": &state, "verifier": &verifier }));
    assert!(e.b.account_complete_sign_in("code", &state).is_err(), "the pending sign-in is used up");
    // the token is sealed in vault.db (DPAPI on Windows), never stored as it is, and signing out wipes it
    assert_eq!(e.b.token().as_deref(), Some("tok"));
    assert!(e.b.kv("account.token").is_some_and(|raw| raw != "tok" && raw.starts_with(if cfg!(windows) { "dpapi:" } else { "plain:" })));
    e.b.account_sign_out().unwrap();
    assert_eq!((e.b.token(), e.b.kv("account.token").as_deref()), (None, Some("")));
}

#[test]
fn a_mod_that_another_switched_on_mod_needs_cannot_be_switched_off_or_removed() {
    let e = Env::new();
    let lib = PackFolder::new("ann/lib", "1.0.0").file("l.txt", b"l").place("l.txt", Some("game:/horizon/l.txt"));
    let app = PackFolder::new("ann/app", "1.0.0").needs("ann/lib", "*").file("a.txt", b"a").place("a.txt", Some("game:/horizon/a.txt"));
    e.b.library_install_from_file(e.pack(lib, "ann_lib-1.0.0.hzpack").to_str().unwrap()).unwrap();
    e.b.library_install_from_file(e.pack(app, "ann_app-1.0.0.hzpack").to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/lib", true).unwrap();
    e.b.library_set_enabled("ann/app", true).unwrap();

    let off = crate::error::user_message(&e.b.library_set_enabled("ann/lib", false).unwrap_err());
    assert!(off.contains("ann/app needs ann/lib") && off.contains("Switch that mod off first"), "{off}");
    assert!(crate::error::user_message(&e.b.library_uninstall("ann/lib").unwrap_err()).contains("ann/app needs ann/lib"));

    // once the one that needs it is off, both can go
    e.b.library_set_enabled("ann/app", false).unwrap();
    e.b.library_set_enabled("ann/lib", false).unwrap();
    e.b.library_uninstall("ann/lib").unwrap();
}

#[test]
fn a_mod_without_one_it_needs_stops_the_launch() {
    let e = Env::new();
    let lib = PackFolder::new("ann/lib", "1.0.0").file("l.txt", b"l").place("l.txt", Some("game:/horizon/l.txt"));
    let app = PackFolder::new("ann/app", "1.0.0").needs("ann/lib", "*").file("a.txt", b"a").place("a.txt", Some("game:/horizon/a.txt"));
    e.b.library_install_from_file(e.pack(app, "ann_app-1.0.0.hzpack").to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/app", true).unwrap();
    for mode in [LaunchMode::Modded, LaunchMode::Safe] {
        for r in [e.b.apply_preview(mode).map(|_| ()), e.b.launch(mode)] {
            let said = crate::error::user_message(&r.unwrap_err());
            assert!(said.contains("ann/app needs ann/lib"), "{said}");
        }
    }
    assert!(e.b.apply_preview(LaunchMode::Stock).is_ok());

    // installed but off is just as missing
    e.b.library_install_from_file(e.pack(lib, "ann_lib-1.0.0.hzpack").to_str().unwrap()).unwrap();
    assert!(e.b.apply_preview(LaunchMode::Modded).is_err());
    e.b.library_set_enabled("ann/lib", true).unwrap();
    assert!(e.b.apply_preview(LaunchMode::Modded).is_ok());
}

#[test]
fn a_launcher_that_exits_while_the_game_goes_on_does_not_end_the_launch() {
    let e = Env::new();
    let tool = e.scratch.path().join("port-launcher.exe");
    std::fs::write(&tool, b"tool").unwrap();
    e.b.launcher_set(tool.to_str().unwrap(), "", true).unwrap();
    e.b.library_install_from_file(e.pack(PackFolder::new("ann/mod-a", "1.0.0").file("a.txt", b"a").place("a.txt", Some("game:/horizon/a.txt")), "ann_mod-a-1.0.0.hzpack").to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/mod-a", true).unwrap();
    e.b.launch(LaunchMode::Modded).unwrap();
    // the launcher process is already gone; the game it started shows up
    *lock(&e.procs.0) = vec!["Game.exe".into()];
    std::thread::sleep(std::time::Duration::from_millis(150));
    assert!(matches!(e.b.launch_state().phase, LaunchPhase::Running), "still running while the game is");
    *lock(&e.procs.0) = Vec::new();
    wait_idle(&e.b);
}

#[test]
fn a_launcher_that_never_shows_a_game_ends_the_launch_after_the_wait() {
    let e = Env::new();
    let tool = e.scratch.path().join("port-launcher.exe");
    std::fs::write(&tool, b"tool").unwrap();
    e.b.launcher_set(tool.to_str().unwrap(), "", true).unwrap();
    e.b.launch(LaunchMode::Stock).unwrap();
    wait_idle(&e.b);
}

#[test]
fn own_images_are_checked_before_they_are_sent_and_need_a_sign_in() {
    let e = Env::new();
    assert!(e.b.account_image("avatar", "AAAA").is_err(), "needs a sign-in");
    e.b.set_kv("account.token", "tok").unwrap();
    assert!(e.b.account_image("cover", "AAAA").is_err());
    assert!(e.b.account_image("avatar", "***").is_err(), "not base64");
    assert!(e.b.account_image("avatar", "").is_err(), "empty");
    let big = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, vec![1u8; 150_001]);
    assert!(e.b.account_image("avatar", &big).is_err(), "over the avatar cap");
    e.api.on("me/image/avatar", Ok(json!({ "avatar": "x", "banner": null, "theme": "", "avatarMode": "upload", "bannerMode": "theme" }).to_string()));
    assert_eq!(e.b.account_image("avatar", "AAAA").unwrap()["avatarMode"], "upload");
    e.b.account_image_remove("avatar").unwrap();
    let seen = lock(&e.api.seen).clone();
    assert!(seen.iter().any(|s| s.starts_with("PUT ") && s.ends_with("/me/image/avatar")));
    assert!(seen.iter().any(|s| s.starts_with("DELETE ") && s.ends_with("/me/image/avatar")));
}

#[test]
fn the_profile_look_is_validated_and_sent_without_the_unset_parts() {
    let e = Env::new();
    assert!(e.b.account_look().is_err(), "needs a sign-in");
    e.b.set_kv("account.token", "tok").unwrap();
    assert!(e.b.account_set_look(Some("sideways"), None, None).is_err());
    assert!(e.b.account_set_look(None, None, Some("t13")).is_err());
    assert!(e.b.account_set_look(None, None, Some("t0")).is_err());
    e.api.on("me/look", Ok(json!({ "avatar": null, "banner": null, "theme": "t5", "avatarMode": "auto", "bannerMode": "theme" }).to_string()));
    assert_eq!(e.b.account_set_look(None, None, Some("t5")).unwrap()["theme"], "t5");
    assert_eq!(e.b.account_look().unwrap()["avatarMode"], "auto");
    assert!(lock(&e.api.seen).iter().any(|s| s.starts_with("PUT ") && s.ends_with("/me/look")));
}

#[test]
fn the_profile_line_is_trimmed_capped_and_needs_a_sign_in() {
    let e = Env::new();
    assert!(e.b.account_bio("hi").is_err(), "needs a sign-in");
    e.b.set_kv("account.token", "tok").unwrap();
    assert!(e.b.account_bio(&"x".repeat(161)).is_err());
    e.api.on("me/bio", Ok("{\"bio\":\"hi\"}".into()));
    assert_eq!(e.b.account_bio("  hi  ").unwrap(), "hi");
    assert!(lock(&e.api.seen).iter().any(|s| s.starts_with("PUT ") && s.ends_with("/me/bio")));
}

#[test]
fn following_needs_a_sign_in_and_a_clean_handle() {
    let e = Env::new();
    assert!(e.b.catalog_follow("sable").is_err(), "needs a sign-in");
    e.b.set_kv("account.token", "tok").unwrap();
    assert!(e.b.catalog_follow("a b").is_err());
    e.api.on("creators/sable/follow", Ok("{\"ok\":true}".into()));
    e.b.catalog_follow("sable").unwrap();
    assert!(lock(&e.api.seen).iter().any(|s| s.starts_with("POST ") && s.ends_with("/creators/sable/follow")));
}

#[test]
fn unfollowing_needs_a_sign_in_and_a_clean_handle() {
    let e = Env::new();
    assert!(e.b.catalog_unfollow("sable").is_err(), "needs a sign-in");
    e.b.set_kv("account.token", "tok").unwrap();
    assert!(e.b.catalog_unfollow("../x").is_err());
    e.api.on("creators/sable/follow", Ok("{\"ok\":true}".into()));
    e.b.catalog_unfollow("sable").unwrap();
    assert!(lock(&e.api.seen).iter().any(|s| s.starts_with("DELETE ") && s.ends_with("/creators/sable/follow")));
}

#[test]
fn notifications_need_a_sign_in_and_are_read_through_the_gateway() {
    let e = Env::new();
    assert!(e.b.catalog_notes().is_err(), "alerts need a sign-in");
    e.b.set_kv("account.token", "tok").unwrap();
    e.api.on("me/notifications/read", Ok("{\"ok\":true}".into()));
    e.api.on("me/notifications", Ok(json!({ "items": [{ "id": "a1", "kind": "new", "ident": "ann/one", "rev": "1.0.0", "title": "One", "creator": "ann", "createdAt": "x", "read": false }], "unread": 1 }).to_string()));
    assert_eq!(e.b.catalog_notes().unwrap()["unread"], 1);
    e.b.catalog_notes_read(&["a1".to_owned()]).unwrap();
    e.b.catalog_notes_read(&[]).unwrap();
    assert!(e.b.catalog_notes_read(&[String::new()]).is_err(), "a malformed id is refused before it leaves");
    let seen = lock(&e.api.seen).clone();
    assert_eq!(seen.iter().filter(|s| s.starts_with("POST ") && s.ends_with("/me/notifications/read")).count(), 2);
}

fn saves_folder(e: &Env) -> PathBuf {
    let dir = e.scratch.path().join("the-saves");
    std::fs::create_dir_all(dir.join("slot1")).unwrap();
    std::fs::write(dir.join("slot1/save.dat"), b"first").unwrap();
    std::fs::write(dir.join("profile.cfg"), b"p1").unwrap();
    dir
}

#[test]
fn a_launch_with_mods_copies_the_saves_first_once_per_change_and_a_stock_launch_does_not() {
    let e = Env::new();
    let dir = saves_folder(&e);
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    assert!(e.b.saves_get().unwrap().snapshots.is_empty() && e.b.saves_get().unwrap().dir.is_empty(), "off until a folder is chosen");
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    assert!(e.b.saves_get().unwrap().snapshots.is_empty(), "no folder chosen, no copy");

    let saves = e.b.saves_set(dir.to_str().unwrap(), 5).unwrap();
    assert_eq!(saves.bytes, Some(7));
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    let list = e.b.saves_get().unwrap().snapshots;
    assert_eq!(list.len(), 1);
    assert_eq!((list[0].files, list[0].bytes), (2, 7));
    assert_eq!(std::fs::read(e.root.join("snapshots").join(&list[0].id).join("data/slot1/save.dat")).unwrap(), b"first");

    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    assert_eq!(e.b.saves_get().unwrap().snapshots.len(), 1, "nothing was saved since, so no second copy");
    std::fs::write(dir.join("slot1/save.dat"), b"second, longer").unwrap();
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    assert_eq!(e.b.saves_get().unwrap().snapshots.len(), 2);
    e.b.launch(LaunchMode::Stock).unwrap();
    wait_idle(&e.b);
    assert_eq!(e.b.saves_get().unwrap().snapshots.len(), 2, "a stock launch changes no mods, so it takes no copy");
}

#[test]
fn putting_a_copy_back_restores_it_exactly_keeps_the_current_saves_as_a_copy_and_needs_the_game_closed() {
    let e = Env::new();
    let dir = saves_folder(&e);
    e.b.saves_set(dir.to_str().unwrap(), 5).unwrap();
    let first = e.b.snapshot_now().unwrap().snapshots[0].id.clone();
    std::fs::write(dir.join("slot1/save.dat"), b"broken by a mod").unwrap();
    std::fs::write(dir.join("new.dat"), b"added later").unwrap();

    *lock(&e.procs.0) = vec!["Game.exe".into()];
    assert!(e.b.snapshot_restore(&first).is_err(), "not while the game runs");
    assert_eq!(std::fs::read(dir.join("slot1/save.dat")).unwrap(), b"broken by a mod");
    *lock(&e.procs.0) = vec![];

    let after = e.b.snapshot_restore(&first).unwrap();
    assert_eq!(std::fs::read(dir.join("slot1/save.dat")).unwrap(), b"first");
    assert_eq!(std::fs::read(dir.join("profile.cfg")).unwrap(), b"p1");
    assert!(!dir.join("new.dat").exists(), "a file added after the copy is gone, as it was then");
    assert_eq!(after.snapshots.len(), 2, "the broken state was copied before it was replaced");
    let safety = after.snapshots.iter().find(|s| s.label.starts_with("Before putting")).unwrap();
    assert_eq!(std::fs::read(e.root.join("snapshots").join(&safety.id).join("data/slot1/save.dat")).unwrap(), b"broken by a mod");
    let leftovers: Vec<_> = std::fs::read_dir(e.scratch.path()).unwrap().flatten().filter(|d| d.file_name().to_string_lossy().contains(".hz-")).collect();
    assert!(leftovers.is_empty(), "no staging or old folder is left behind");
}

#[test]
fn the_save_folder_and_copy_names_are_checked_and_old_copies_are_pruned_but_never_the_one_being_restored() {
    let e = Env::new();
    let dir = saves_folder(&e);
    let ok = dir.to_str().unwrap();
    assert!(e.b.saves_set("relative/path", 5).is_err());
    assert!(e.b.saves_set(e.scratch.path().join("missing").to_str().unwrap(), 5).is_err());
    assert!(e.b.saves_set(dir.join("profile.cfg").to_str().unwrap(), 5).is_err(), "a file is not a folder");
    assert!(e.b.saves_set(e.root.to_str().unwrap(), 5).is_err(), "HorizonMods' own folder");
    assert!(e.b.saves_set(e.root.join("snapshots").to_str().unwrap(), 5).is_err() || !e.root.join("snapshots").exists());
    assert!(e.b.saves_set(ok, 0).is_err() && e.b.saves_set(ok, 21).is_err());
    e.b.saves_set(ok, 2).unwrap();

    for bad in ["", "../x", "1-2-3", "abc-1", "1", "1-", "-1", "1700000000-1/../..", "1700000000-1\\x"] {
        assert!(e.b.snapshot_restore(bad).is_err() && e.b.snapshot_delete(bad).is_err(), "{bad:?}");
    }
    assert!(e.b.snapshot_restore("1700000000-1").is_err(), "valid shape, but no such copy");

    let ids: Vec<String> = (0..4).map(|i| {
        std::fs::write(dir.join("profile.cfg"), format!("version {}", "x".repeat(i))).unwrap();
        e.b.snapshot_before_launch();
        e.b.saves_get().unwrap().snapshots[0].id.clone()
    }).collect();
    let kept: Vec<String> = e.b.saves_get().unwrap().snapshots.into_iter().map(|s| s.id).collect();
    assert_eq!(kept, [ids[3].clone(), ids[2].clone()], "only the newest two stay, newest first");

    e.b.snapshot_restore(&ids[2]).unwrap();
    let after = e.b.saves_get().unwrap().snapshots;
    assert!(after.iter().any(|s| s.id == ids[2]), "the copy that was put back is not pruned by the safety copy");
    assert_eq!(after.len(), 3, "the safety copy, the newest, and the spared one: the next copy prunes back to two");
    e.b.snapshot_delete(&after[0].id).unwrap();
    assert_eq!(e.b.saves_get().unwrap().snapshots.len(), 2);
    assert_eq!(e.b.saves_set("", 5).unwrap().dir, "", "empty turns it off, copies stay");
    assert_eq!(e.b.saves_get().unwrap().snapshots.len(), 2);
}

#[test]
fn a_missing_save_folder_or_a_failed_copy_never_stops_a_launch() {
    let e = Env::new();
    let dir = saves_folder(&e);
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    e.b.saves_set(dir.to_str().unwrap(), 5).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    assert_eq!(lock(&e.spawner.started).len(), 1, "the game started anyway");
    assert!(e.b.saves_get().unwrap().snapshots.is_empty());
    assert!(e.b.snapshot_now().is_err(), "a copy you ask for says what is wrong");
}

mod discover;

#[test]
fn notices_are_returned_once_oldest_first() {
    let e = Env::new();
    let before = e.b.notices_unread().unwrap().len();
    e.b.notice("saves", "first");
    e.b.notice("revoked", "second");
    let list = e.b.notices_unread().unwrap();
    let bodies: Vec<&str> = list.iter().skip(before).map(|n| n.body.as_str()).collect();
    assert_eq!(bodies, ["first", "second"]);
    assert_eq!(list.last().unwrap().kind, "revoked");
    e.b.notices_read(&list.iter().map(|n| n.id).collect::<Vec<_>>()).unwrap();
    assert!(e.b.notices_unread().unwrap().is_empty());
}

// ---- the signed mod index ----

/// Seed of the index key this test build trusts (see `open`); public, tests only.
const TEST_INDEX_SEED: [u8; 32] = [0x17; 32];

/// Every file of a pack with its sha256 and size, sorted by path, as the index lists them.
fn index_files(e: &Env, pack: &std::path::Path) -> Value {
    let dir = e.scratch.path().join(format!("hash-{}", pack.file_name().unwrap().to_string_lossy()));
    let staged = hz_apply::stage(pack, &dir, None).unwrap();
    let mut out = Vec::new();
    fn walk(root: &std::path::Path, d: &std::path::Path, out: &mut Vec<Value>) {
        for f in std::fs::read_dir(d).unwrap().flatten() {
            let p = f.path();
            if p.is_dir() {
                walk(root, &p, out);
            } else {
                let rel = p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                out.push(json!({"path": rel, "sha256": hz_pack::hash::sha256_file(&p).unwrap(), "size": std::fs::metadata(&p).unwrap().len()}));
            }
        }
    }
    walk(&staged.dir, &staged.dir, &mut out);
    out.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
    Value::Array(out)
}

fn release(e: &Env, rev: &str, pack: &std::path::Path) -> Value {
    let bytes = std::fs::read(pack).unwrap();
    json!({"rev": rev, "channel": "release", "builds": [], "archive": {"sha256": hz_pack::hash::sha256_hex(&bytes), "size": bytes.len(), "at": "x"}, "files": index_files(e, pack)})
}

/// Serves a signed index with these mods at /v1/index. The fake clock is 2027-01-15. Issued 14 days before it expires, as the
/// index workflow signs it (an index may be valid for at most 15 days).
fn serve_index(e: &Env, seq: u64, mods: Value, expires: &str) {
    use base64::Engine;
    use ed25519_dalek::Signer;
    let issued = super::time::iso_utc(hz_index::time::parse_utc(expires).unwrap() - 14 * 86_400);
    let index = json!({"kind": "horizon.index", "schema": 1, "seq": seq, "issuedAt": issued, "expiresAt": expires, "source": {"repo": "t", "run": "1"}, "mods": mods});
    let sig = ed25519_dalek::SigningKey::from_bytes(&TEST_INDEX_SEED).sign(hz_atlas::canon::canonical_json(&index).as_bytes());
    let raw = json!({"index": index, "keyId": "test-index", "signature": base64::engine::general_purpose::STANDARD.encode(sig.to_bytes())});
    e.api.on("/v1/index", Ok(raw.to_string()));
}

/// For tests that are not about the index: the reviewed list holds exactly this release, so installs are allowed.
fn reviewed(e: &Env, ident: &str, rev: &str, pack: &std::path::Path) {
    serve_index(e, 1, json!([{"ident": ident, "releases": [release(e, rev, pack)]}]), LIVE);
    e.b.index_refresh().unwrap();
}

const LIVE: &str = "2027-01-29T00:00:00Z";

mod revoked;

/// A build that can verify the reviewed list but has no copy yet blocks no launch, and vouches for nothing: every mod counts
/// as unreviewed and code in it is warned about.
#[test]
fn without_an_index_nothing_is_blocked_and_nothing_counts_as_reviewed() {
    let e = Env::new();
    assert_eq!(e.b.index_status().state, "missing");
    assert!(e.b.index_refresh().is_err(), "no index served: the error is reported, nothing is blocked");
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    assert_eq!(e.b.library_list().unwrap()[0].review, "unreviewed");
    let q = PackFolder::new("bob/code", "1.0.0").file("x.asi", b"MZ").place("x.asi", Some("game:/horizon/x.asi"));
    e.b.library_install_from_file(e.pack(q, "bob_code-1.0.0.hzpack").to_str().unwrap()).unwrap();
    e.b.library_set_enabled("bob/code", true).unwrap();
    let mods = e.b.enabled_plan_mods().unwrap();
    e.b.verify_before_launch(&mods).unwrap();
    let warnings = e.b.unreviewed_code_warnings(&mods);
    assert!(warnings.len() == 1 && warnings[0].starts_with("bob/code contains a DLL"), "{warnings:?}");
}

#[test]
fn nothing_is_installed_while_the_reviewed_list_was_never_loaded() {
    let e = Env::new();
    let pack = e.pack(PackFolder::new("ann/one", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/f")), "dl.hzpack");
    ticket_for(&e, "ann/one", "1.0.0", &pack);
    let err = e.b.catalog_install("ann/one", Some("1.0.0")).unwrap_err();
    assert!(err.message.contains("reviewed mods has not been loaded"), "{err}");
    assert!(e.b.library_list().unwrap().is_empty());
}

#[test]
fn installs_take_only_the_reviewed_file_and_check_every_file_after_staging() {
    let e = Env::new();
    let pack = e.pack(PackFolder::new("ann/one", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/f")), "dl.hzpack");
    let other = e.pack(PackFolder::new("ann/one", "1.0.0").file("f", b"2").place("f", Some("game:/horizon/f")), "other.hzpack");
    serve_index(&e, 1, json!([{"ident": "ann/one", "releases": [release(&e, "1.0.0", &pack)]}]), LIVE);
    assert_eq!(e.b.index_refresh().unwrap().state, "fresh");

    // The server offering a different file than the reviewed one: nothing is downloaded.
    ticket_for(&e, "ann/one", "1.0.0", &other);
    let err = e.b.catalog_install("ann/one", Some("1.0.0")).unwrap_err();
    assert_eq!(err.code, ErrorCode::Unsafe, "{err}");
    assert!(e.b.catalog_install("ann/one", Some("2.0.0")).unwrap_err().message.contains("not in the list of reviewed releases"));

    ticket_for(&e, "ann/one", "1.0.0", &pack);
    e.b.catalog_install("ann/one", None).unwrap(); // the newest reviewed release
    wait_until("the transfer", || e.b.transfers_list().iter().any(|t| t.state == TransferState::Done));
    assert_eq!(e.b.library_list().unwrap()[0].review, "reviewed");
}

#[test]
fn revoked_releases_are_switched_off_and_stay_off() {
    let e = Env::new();
    let p = PackFolder::new("ann/one", "1.0.0").file("f.bin", b"x").place("f.bin", Some("game:/horizon/a.cfg"));
    let pack = e.pack(p, "ann_one-1.0.0.hzpack");
    e.b.library_install_from_file(pack.to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/one", true).unwrap();
    let mut rel = release(&e, "1.0.0", &pack);
    serve_index(&e, 1, json!([{"ident": "ann/one", "releases": [rel.clone()]}]), LIVE);
    e.b.index_refresh().unwrap();
    assert_eq!(e.b.library_list().unwrap()[0].review, "reviewed", "a file from elsewhere that is exactly the reviewed release");

    rel["revoked"] = json!({"at": "2027-01-14T00:00:00Z", "reason": "malware"});
    serve_index(&e, 2, json!([{"ident": "ann/one", "releases": [rel]}]), LIVE);
    e.b.index_refresh().unwrap();
    let m = &e.b.library_list().unwrap()[0];
    assert_eq!((m.enabled, m.revoked.as_deref()), (false, Some("malware")));
    assert!(e.b.library_set_enabled("ann/one", true).unwrap_err().message.contains("revoked"));
    assert!(e.b.library_install_from_file(pack.to_str().unwrap()).unwrap_err().message.contains("revoked"));

    // An older index cannot bring it back.
    serve_index(&e, 1, json!([]), LIVE);
    assert!(e.b.index_refresh().is_err());
    assert!(e.b.library_list().unwrap()[0].revoked.is_some());
}

#[test]
fn an_imported_loadout_keeps_the_name_limit_names_missing_mods_and_drops_revoked_pins() {
    let e = Env::new();
    let p = PackFolder::new("ann/one", "1.0.0").file("f.bin", b"x").place("f.bin", Some("game:/horizon/a.cfg"));
    let pack = e.pack(p, "ann_one-1.0.0.hzpack");
    e.b.library_install_from_file(pack.to_str().unwrap()).unwrap();
    let mut rel = release(&e, "1.0.0", &pack);
    rel["revoked"] = json!({"at": "2027-01-14T00:00:00Z", "reason": "malware"});
    serve_index(&e, 1, json!([{"ident": "ann/one", "releases": [rel]}]), LIVE);
    e.b.index_refresh().unwrap();

    let file = json!({"format": "hz-loadout", "version": 1, "name": "N".repeat(500), "entries": [
        {"ident": "ann/one", "enabled": true, "pinned_rev": "1.0.0", "tunables": {}},
        {"ident": "ann/ghost", "enabled": true, "pinned_rev": null, "tunables": {}},
    ]});
    let path = e.scratch.path().join("shared.hzloadout");
    std::fs::write(&path, file.to_string()).unwrap();
    let l = e.b.loadouts_import(path.to_str().unwrap()).unwrap();
    assert_eq!(l.name.chars().count(), 60, "the same limit as creating one (issue 60)");
    assert_eq!((l.enabled_count, l.missing.clone()), (1, vec!["ann/ghost".to_owned()]), "a mod that is not installed is named, not counted (issue 61)");
    assert_eq!(l.dropped_pins, ["ann/one 1.0.0 (malware)"], "issue 62");
    assert!(l.revoked_pins.is_empty(), "the pin is gone");
    let again = e.b.loadouts_import(path.to_str().unwrap()).unwrap();
    assert!(again.name.ends_with(" (2)") && again.name.chars().count() == 60, "{}", again.name);
    let listed = e.b.loadouts_list().unwrap().into_iter().find(|x| x.id == l.id).unwrap();
    assert!(listed.dropped_pins.is_empty() && listed.missing == ["ann/ghost"], "the list keeps naming what is missing");
}

#[test]
fn a_lifted_revocation_is_announced_once_and_the_mod_can_be_switched_on_again() {
    let e = Env::new();
    let p = PackFolder::new("ann/one", "1.0.0").file("f.bin", b"x").place("f.bin", Some("game:/horizon/a.cfg"));
    let pack = e.pack(p, "ann_one-1.0.0.hzpack");
    e.b.library_install_from_file(pack.to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/one", true).unwrap();
    // Switched off by the player, never revoked: never announced.
    e.mod_on("bob/other", "1.0.0", "b.cfg");
    e.b.library_set_enabled("bob/other", false).unwrap();
    let rel = release(&e, "1.0.0", &pack);
    let mut revoked = rel.clone();
    revoked["revoked"] = json!({"at": "2027-01-14T00:00:00Z", "reason": "malware"});
    serve_index(&e, 1, json!([{"ident": "ann/one", "releases": [revoked.clone()]}]), LIVE);
    e.b.index_refresh().unwrap();
    assert!(!e.b.library_list().unwrap().iter().find(|m| m.ident == "ann/one").unwrap().enabled);

    // Still revoked in the next index: nothing new.
    serve_index(&e, 2, json!([{"ident": "ann/one", "releases": [revoked.clone()]}]), LIVE);
    e.b.index_refresh().unwrap();
    let lifted = |e: &Env| e.b.vault().notices(false).unwrap().into_iter().filter(|n| n.kind == "unrevoked").collect::<Vec<_>>();
    assert!(lifted(&e).is_empty());

    // Two admins overturned it: the index signs it as not revoked. The player is told, the mod stays off until they switch it on.
    serve_index(&e, 3, json!([{"ident": "ann/one", "releases": [rel.clone()]}]), LIVE);
    e.b.index_refresh().unwrap();
    let notes = lifted(&e);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(notes[0].body.contains("ann/one") && !notes[0].body.contains("bob/other") && notes[0].body.contains("switch it on again"), "{}", notes[0].body);
    let m = e.b.library_list().unwrap().into_iter().find(|m| m.ident == "ann/one").unwrap();
    assert_eq!((m.enabled, m.revoked), (false, None));
    e.b.library_set_enabled("ann/one", true).unwrap();

    // Said once.
    serve_index(&e, 4, json!([{"ident": "ann/one", "releases": [rel.clone()]}]), LIVE);
    e.b.index_refresh().unwrap();
    assert_eq!(lifted(&e).len(), 1);
}

#[test]
fn a_lifted_revocation_of_a_mod_removed_since_is_not_announced() {
    let e = Env::new();
    let p = PackFolder::new("ann/one", "1.0.0").file("f.bin", b"x").place("f.bin", Some("game:/horizon/a.cfg"));
    let pack = e.pack(p, "ann_one-1.0.0.hzpack");
    e.b.library_install_from_file(pack.to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/one", true).unwrap();
    let rel = release(&e, "1.0.0", &pack);
    let mut revoked = rel.clone();
    revoked["revoked"] = json!({"at": "2027-01-14T00:00:00Z", "reason": "malware"});
    serve_index(&e, 1, json!([{"ident": "ann/one", "releases": [revoked.clone()]}]), LIVE);
    e.b.index_refresh().unwrap();
    e.b.library_uninstall("ann/one").unwrap();
    serve_index(&e, 2, json!([{"ident": "ann/one", "releases": [rel.clone()]}]), LIVE);
    e.b.index_refresh().unwrap();
    assert!(e.b.vault().notices(false).unwrap().iter().all(|n| n.kind != "unrevoked"));
}

#[test]
fn a_launch_with_only_a_revoked_mod_names_it() {
    let e = Env::new();
    let p = PackFolder::new("ann/one", "1.0.0").file("f.bin", b"x").place("f.bin", Some("game:/horizon/a.cfg"));
    let pack = e.pack(p, "ann_one-1.0.0.hzpack");
    e.b.library_install_from_file(pack.to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/one", true).unwrap();
    let mut rel = release(&e, "1.0.0", &pack);
    rel["revoked"] = json!({"at": "2027-01-14T00:00:00Z", "reason": "malware"});
    serve_index(&e, 1, json!([{"ident": "ann/one", "releases": [rel]}]), LIVE);
    e.b.index_refresh().unwrap();
    let err = e.b.launch(LaunchMode::Modded).unwrap_err();
    assert!(err.message.contains("No mods are switched on") && err.message.contains("revoked ann/one"), "{err}");
}

#[test]
fn the_adult_content_choice_ends_with_the_account() {
    let e = Env::new();
    e.b.settings_update(super::dto::SettingsPatch { nsfw: Some(true), ..Default::default() }).unwrap();
    assert!(e.b.settings_get().stored.nsfw);
    e.b.account_sign_out().unwrap();
    assert!(!e.b.settings_get().stored.nsfw);
}

#[test]
fn a_revocation_switches_the_mod_off_in_every_loadout_not_only_the_active_one() {
    let e = Env::new();
    let p = PackFolder::new("ann/one", "1.0.0").file("f.bin", b"x").place("f.bin", Some("game:/horizon/a.cfg"));
    let pack = e.pack(p, "ann_one-1.0.0.hzpack");
    e.b.library_install_from_file(pack.to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/one", true).unwrap();
    let first = e.b.loadouts_list().unwrap().into_iter().find(|l| l.active).unwrap();
    let second = e.b.loadouts_duplicate(&first.id).unwrap();
    assert_eq!(second.enabled_count, 1);

    let mut rel = release(&e, "1.0.0", &pack);
    rel["revoked"] = json!({"at": "2027-01-14T00:00:00Z", "reason": "malware"});
    serve_index(&e, 1, json!([{"ident": "ann/one", "releases": [rel]}]), LIVE);
    e.b.index_refresh().unwrap();
    assert!(e.b.loadouts_list().unwrap().iter().all(|l| l.enabled_count == 0), "off in the inactive loadout too");
    e.b.loadouts_activate(&second.id).unwrap();
    assert!(!e.b.library_list().unwrap()[0].enabled);
    let notes = e.b.vault().notices(true).unwrap();
    assert_eq!(notes.iter().filter(|n| n.kind == "revoked").count(), 1, "one notice, the mod named once: {notes:?}");
}

#[test]
fn a_changed_dll_of_a_reviewed_release_blocks_the_launch_and_unreviewed_code_is_flagged() {
    let e = Env::new();
    let p = PackFolder::new("ann/plug", "1.0.0").file("native/plug.dll", b"MZ reviewed").place("native/plug.dll", Some("game:/horizon/plugins/plug.dll"));
    let pack = e.pack(p, "ann_plug-1.0.0.hzpack");
    e.b.library_install_from_file(pack.to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/plug", true).unwrap();
    e.mod_on("bob/other", "1.0.0", "b.cfg");
    let q = PackFolder::new("bob/code", "1.0.0").file("x.asi", b"MZ").place("x.asi", Some("game:/horizon/x.asi"));
    e.b.library_install_from_file(e.pack(q, "bob_code-1.0.0.hzpack").to_str().unwrap()).unwrap();
    e.b.library_set_enabled("bob/code", true).unwrap();
    serve_index(&e, 1, json!([{"ident": "ann/plug", "releases": [release(&e, "1.0.0", &pack)]}]), LIVE);
    e.b.index_refresh().unwrap();

    let mods = e.b.enabled_plan_mods().unwrap();
    e.b.verify_before_launch(&mods).unwrap();
    let warnings = e.b.unreviewed_code_warnings(&mods);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].starts_with("bob/code contains a DLL"), "only the unreviewed mod with code: {warnings:?}");
    let lib = e.b.library_list().unwrap();
    assert!(lib.iter().any(|m| m.ident == "bob/code" && m.native_code && m.review == "unreviewed"));

    std::fs::write(e.b.staged_dir("ann/plug", "1.0.0").join("native/plug.dll"), b"MZ swapped").unwrap();
    let err = e.b.verify_before_launch(&mods).unwrap_err();
    assert!(err.message.contains("native/plug.dll") && err.message.contains("no longer the reviewed file"), "{err}");
}

/// The launch check skips hashing files whose size and time are as at the last full check, but never for what can run: here a
/// file with a harmless name that the pack places as a program, swapped for other bytes of the same length with its time put
/// back.
#[test]
fn a_file_placed_under_a_program_name_is_hashed_again_at_every_launch() {
    let e = Env::new();
    let p = PackFolder::new("ann/hook", "1.0.0").file("data.bin", b"reviewed bytes").file("tex.dds", b"texture").place("data.bin", Some("game:/horizon/loader.exe")).place("tex.dds", Some("game:/horizon/tex.dds"));
    let pack = e.pack(p, "ann_hook-1.0.0.hzpack");
    e.b.library_install_from_file(pack.to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/hook", true).unwrap();
    serve_index(&e, 1, json!([{"ident": "ann/hook", "releases": [release(&e, "1.0.0", &pack)]}]), LIVE);
    e.b.index_refresh().unwrap();
    let mods = e.b.enabled_plan_mods().unwrap();
    e.b.verify_before_launch(&mods).unwrap(); // the full check, which records sizes and times
    e.b.verify_before_launch(&mods).unwrap(); // and the quick one passes too

    let file = e.b.staged_dir("ann/hook", "1.0.0").join("data.bin");
    let when = std::fs::metadata(&file).unwrap().modified().unwrap();
    std::fs::write(&file, b"swapped bytes!").unwrap();
    std::fs::OpenOptions::new().write(true).open(&file).unwrap().set_modified(when).unwrap();
    let err = e.b.verify_before_launch(&mods).unwrap_err();
    assert!(err.message.contains("data.bin") && err.message.contains("no longer the reviewed file"), "{err}");
}

#[test]
fn an_expired_index_pauses_installs_and_updates_but_not_launches() {
    let e = Env::new();
    let pack = e.pack(PackFolder::new("ann/one", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/f")), "dl.hzpack");
    serve_index(&e, 1, json!([{"ident": "ann/one", "releases": [release(&e, "1.0.0", &pack)]}]), "2027-01-10T00:00:00Z");
    e.b.index_refresh().unwrap();
    assert_eq!(e.b.index_status().state, "expired");
    ticket_for(&e, "ann/one", "1.0.0", &pack);
    assert!(e.b.catalog_install("ann/one", Some("1.0.0")).unwrap_err().message.contains("paused"));
    e.mod_on("bob/other", "1.0.0", "b.cfg");
    e.b.verify_before_launch(&e.b.enabled_plan_mods().unwrap()).unwrap();
}

#[test]
fn an_emergency_revocation_reaches_the_next_launch_not_the_next_refresh() {
    let e = Env::new();
    let p = PackFolder::new("ann/one", "1.0.0").file("f.bin", b"x").place("f.bin", Some("game:/horizon/a.cfg"));
    let pack = e.pack(p, "ann_one-1.0.0.hzpack");
    e.b.library_install_from_file(pack.to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/one", true).unwrap();
    e.mod_on("bob/other", "1.0.0", "b.cfg");
    let mut rel = release(&e, "1.0.0", &pack);
    serve_index(&e, 1, json!([{"ident": "ann/one", "releases": [rel.clone()]}]), LIVE);
    e.b.index_refresh().unwrap();

    // Moderators revoke it in an emergency; the signed index has it a few minutes later.
    rel["revoked"] = json!({"at": "2027-01-15T08:05:00Z", "reason": "malware"});
    serve_index(&e, 2, json!([{"ident": "ann/one", "releases": [rel]}]), LIVE);

    // Under a minute since the last fetch: the launch uses the cached index (no request per click).
    e.b.index_refresh_before_launch();
    assert!(e.b.library_list().unwrap().iter().any(|m| m.ident == "ann/one" && m.enabled));

    // A few minutes later, long before the hourly refresh: the launch fetches it and runs without the revoked mod.
    e.clock.advance(5 * 60);
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    let lib = e.b.library_list().unwrap();
    let revoked = lib.iter().find(|m| m.ident == "ann/one").unwrap();
    assert_eq!((revoked.enabled, revoked.revoked.as_deref()), (false, Some("malware")));
    assert!(lib.iter().any(|m| m.ident == "bob/other" && m.enabled), "the rest still launches");
    assert!(!e.game.join("horizon/a.cfg").exists(), "the revoked mod's file is not deployed");
    assert!(e.game.join("horizon/b.cfg").exists());
}

/// An update runs the installer by itself after the launcher closed: a question there leaves the player with neither. And the launcher
/// says it is the version Cargo knows, while the release and the updater go by the one in tauri.conf.json.
#[test]
fn an_update_asks_nothing_and_shows_its_own_version() {
    let conf: serde_json::Value = serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
    assert_eq!(conf["bundle"]["windows"]["nsis"]["displayLanguageSelector"], false, "the installer would ask for a language in the middle of an update");
    assert_eq!(conf["version"], env!("CARGO_PKG_VERSION"), "change the version in Cargo.toml and tauri.conf.json together");
}

/// The index, the Atlas and the app updater each have their own key: a leak of one never lets anyone sign for another.
/// This fails if a production index key is ever pasted in as a copy of the updater's or the Atlas's.
#[test]
fn the_index_never_reuses_the_updater_or_atlas_key() {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    let conf: Value = serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
    let text = String::from_utf8(b64.decode(conf["plugins"]["updater"]["pubkey"].as_str().unwrap()).unwrap()).unwrap();
    // minisign public key: "Ed", an 8-byte key id, then the 32-byte ed25519 key.
    let raw = b64.decode(text.lines().nth(1).unwrap()).unwrap();
    assert_eq!((raw.len(), &raw[..2]), (42, &b"Ed"[..]));
    let updater: [u8; 32] = raw[10..].try_into().unwrap();
    for (id, key) in hz_index::keys::EMBEDDED {
        assert_ne!(*key, updater, "index key {id} is the app updater's key");
        assert!(hz_atlas::keys::EMBEDDED.iter().all(|(_, a)| a != key), "index key {id} is also an Atlas key");
    }
    assert!(hz_atlas::keys::EMBEDDED.iter().all(|(_, a)| *a != updater), "an Atlas key is the app updater's key");
}

#[test]
fn repair_downloads_a_reviewed_release_again_when_its_code_changed_on_disk() {
    let e = Env::new();
    let p = PackFolder::new("ann/plug", "1.0.0").file("native/plug.dll", b"MZ reviewed").place("native/plug.dll", Some("game:/horizon/plugins/plug.dll"));
    let pack = e.pack(p, "plug-dl.hzpack");
    serve_index(&e, 1, json!([{"ident": "ann/plug", "releases": [release(&e, "1.0.0", &pack)]}]), LIVE);
    e.b.index_refresh().unwrap();
    ticket_for(&e, "ann/plug", "1.0.0", &pack);
    e.b.catalog_install("ann/plug", Some("1.0.0")).unwrap();
    wait_until("the install", || e.b.transfers_list().iter().any(|t| t.state == TransferState::Done));
    e.b.library_set_enabled("ann/plug", true).unwrap();
    assert!(e.b.library_repair("ann/plug").unwrap_err().message.contains("look fine"));

    let dll = e.b.staged_dir("ann/plug", "1.0.0").join("native/plug.dll");
    std::fs::write(&dll, b"MZ swapped").unwrap();
    assert!(!e.b.library_list().unwrap()[0].code_changed, "nothing is offered before a launch notices it");
    assert!(e.b.verify_before_launch(&e.b.enabled_plan_mods().unwrap()).unwrap_err().message.contains("Press Repair"));
    assert!(e.b.library_list().unwrap()[0].code_changed, "the Garage now offers Repair");
    e.b.library_repair("ann/plug").unwrap();
    wait_until("the repair", || e.b.transfers_list().iter().all(|t| t.state == TransferState::Done));
    assert_eq!(std::fs::read(&dll).unwrap(), b"MZ reviewed");
    assert!(!e.b.library_list().unwrap()[0].code_changed, "a fresh reviewed copy clears it");
    e.b.verify_before_launch(&e.b.enabled_plan_mods().unwrap()).unwrap();
}

#[test]
fn a_release_approved_after_the_last_refresh_installs_without_waiting_for_the_hourly_one() {
    let e = Env::new();
    let old = e.pack(PackFolder::new("ann/old", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/f")), "old.hzpack");
    serve_index(&e, 1, json!([{"ident": "ann/old", "releases": [release(&e, "1.0.0", &old)]}]), LIVE);
    e.b.index_refresh().unwrap();

    // Approved and signed a few minutes later.
    let new = e.pack(PackFolder::new("ann/new", "1.0.0").file("g", b"2").place("g", Some("game:/horizon/g")), "new.hzpack");
    serve_index(&e, 2, json!([{"ident": "ann/old", "releases": [release(&e, "1.0.0", &old)]}, {"ident": "ann/new", "releases": [release(&e, "1.0.0", &new)]}]), LIVE);
    ticket_for(&e, "ann/new", "1.0.0", &new);

    // Under a minute since the last fetch: no new request, the release is not known yet.
    assert!(e.b.catalog_install("ann/new", Some("1.0.0")).unwrap_err().message.contains("not in the list of reviewed releases yet"));
    // Minutes later, long before the hourly refresh: Get fetches the list once and installs.
    e.clock.advance(5 * 60);
    e.b.catalog_install("ann/new", Some("1.0.0")).unwrap();
    wait_until("the install", || e.b.transfers_list().iter().any(|t| t.state == TransferState::Done));
    assert_eq!(e.b.index_status().seq, Some(2));
}

#[test]
fn the_garage_shows_what_a_schema_2_pack_says_it_does() {
    let e = Env::new();
    let p = PackFolder::new("ann/menu", "1.0.0")
        .file("f.bin", b"x")
        .place("f.bin", Some("game:/horizon/a.cfg"))
        .field("schema", json!(2))
        .field("licence", json!("CC-BY-4.0"))
        .field("features", json!({"spawns": true, "network": false}));
    e.b.library_install_from_file(e.pack(p, "menu.hzpack").to_str().unwrap()).unwrap();
    e.mod_on("bob/old", "1.0.0", "b.cfg");
    let lib = e.b.library_list().unwrap();
    let m = lib.iter().find(|m| m.ident == "ann/menu").unwrap();
    assert_eq!((m.licence.as_str(), m.features.clone(), m.permissions.clone()), ("CC-BY-4.0", vec!["spawns".to_owned()], vec![]));
    let old = lib.iter().find(|m| m.ident == "bob/old").unwrap();
    assert_eq!((old.licence.as_str(), old.features.len()), ("MIT", 0), "schema 1: only the licence");
}

#[test]
fn a_sign_in_the_app_has_not_seen_raises_a_notice_once() {
    let e = Env::new();
    for (k, v) in [("account.token", "tok"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    let sessions = |ids: &[&str]| json!({"level": "standard", "passkeys": [], "sessions": ids.iter().map(|i| json!({"id": i, "label": format!("device {i}"), "current": *i == "a"})).collect::<Vec<_>>()}).to_string();
    let count = |e: &Env| e.b.notices_unread().unwrap().iter().filter(|n| n.kind == "security").count();
    e.api.on("me/security", Ok(sessions(&["a", "b"])));
    e.b.account_security().unwrap();
    assert_eq!(count(&e), 0, "the first look only records what exists");
    e.api.on("me/security", Ok(sessions(&["a", "b", "c"])));
    e.b.account_security().unwrap();
    e.b.account_security().unwrap();
    assert_eq!(count(&e), 1, "a new one is announced once");
}

#[test]
fn a_followed_port_with_releases_is_compared_by_release_tag_and_older_follows_by_commit() {
    let e = Env::new();
    let url = "https://github.com/ann/rel";
    e.b.set_kv("ports.installed", &json!([{"id": "ann-rel", "name": "Rel", "url": url, "exe": "x.exe", "args": "", "standalone": true, "folder": "", "home": "", "ownFolder": true}]).to_string()).unwrap();
    e.api.on("api.github.com/repos/ann/rel/commits", Ok(r#"[{"sha":"aaa111"}]"#.into()));
    e.api.on("api.github.com/repos/ann/rel/releases/latest", Ok(r#"{"tag_name":"v1"}"#.into()));
    e.b.ports_follow("Rel", url).unwrap();
    assert_eq!(e.b.ports_followed()[0].seen, "tag:v1");
    // new commits without a new release are not an update
    e.api.on("api.github.com/repos/ann/rel/commits", Ok(r#"[{"sha":"bbb222"}]"#.into()));
    assert!(e.b.ports_check().is_empty());
    e.api.on("api.github.com/repos/ann/rel/releases/latest", Ok(r#"{"tag_name":"v2"}"#.into()));
    assert_eq!(e.b.ports_check().len(), 1);
    e.b.ports_mark_updated(url).unwrap();
    assert!(e.b.ports_check().is_empty());
    // an older follow holds a commit and keeps being compared by commit, so switching causes no false notice
    e.b.set_kv("ports.followed", &json!([{"name": "Rel", "url": url, "seen": "bbb222"}]).to_string()).unwrap();
    assert!(e.b.ports_check().is_empty());
}

#[test]
fn an_account_the_server_no_longer_knows_is_logged_out_with_one_notice() {
    let e = Env::new();
    for (k, v) in [("account.token", "tok"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    e.api.on("me", Err(crate::error::invalid("unknown user Sign in and try again.")));
    assert!(e.b.account_age().is_err());
    assert!(e.b.token().is_none(), "the saved session is dropped");
    let count = |e: &Env| e.b.notices_unread().unwrap().iter().filter(|n| n.body.starts_with("You've been logged out")).count();
    assert_eq!(count(&e), 1);
    let _ = e.b.account_age();
    assert_eq!(count(&e), 1, "a guest is not told again");
}

#[test]
fn a_changed_data_file_of_a_reviewed_release_blocks_the_launch_and_repair_downloads_it_again() {
    let e = Env::new();
    let p = PackFolder::new("ann/tex", "1.0.0").file("files/data.bin", b"reviewed data").place("files/data.bin", Some("game:/horizon/assets/data.bin"));
    let pack = e.pack(p, "tex-dl.hzpack");
    serve_index(&e, 1, json!([{"ident": "ann/tex", "releases": [release(&e, "1.0.0", &pack)]}]), LIVE);
    e.b.index_refresh().unwrap();
    ticket_for(&e, "ann/tex", "1.0.0", &pack);
    e.b.catalog_install("ann/tex", Some("1.0.0")).unwrap();
    wait_until("the install", || e.b.transfers_list().iter().any(|t| t.state == TransferState::Done));
    e.b.library_set_enabled("ann/tex", true).unwrap();
    let mods = e.b.enabled_plan_mods().unwrap();
    e.b.verify_before_launch(&mods).unwrap();
    e.b.verify_before_launch(&mods).unwrap(); // the second check uses the recorded sizes and times
    assert!(e.b.library_repair("ann/tex").unwrap_err().message.contains("look fine"));

    let data = e.b.staged_dir("ann/tex", "1.0.0").join("files/data.bin");
    std::fs::write(&data, b"corrupted").unwrap();
    let err = e.b.verify_before_launch(&mods).unwrap_err();
    assert!(err.message.contains("files/data.bin") && err.message.contains("no longer the reviewed file"), "{err}");
    assert!(e.b.library_list().unwrap()[0].code_changed, "the Garage offers Repair");
    e.b.library_repair("ann/tex").unwrap();
    wait_until("the repair", || e.b.transfers_list().iter().all(|t| t.state == TransferState::Done));
    assert_eq!(std::fs::read(&data).unwrap(), b"reviewed data");
    e.b.verify_before_launch(&mods).unwrap();

    // A file added next to the reviewed ones counts too.
    std::fs::write(e.b.staged_dir("ann/tex", "1.0.0").join("files/extra.dll"), b"MZ").unwrap();
    assert!(e.b.verify_before_launch(&mods).unwrap_err().message.contains("files/extra.dll"));
}

#[test]
fn a_release_the_index_lists_by_one_hash_installs_and_its_changes_are_noticed() {
    let e = Env::new();
    let p = PackFolder::new("ann/tex", "1.0.0").file("files/data.bin", b"reviewed data").place("files/data.bin", Some("game:/horizon/assets/data.bin"));
    let pack = e.pack(p, "tex-dl.hzpack");
    let short = |sha: Option<String>| {
        let mut r = release(&e, "1.0.0", &pack);
        let all: Vec<hz_index::FileHash> = serde_json::from_value(r["files"].take()).unwrap();
        r["files"] = json!([]); // it holds no code
        r["allFiles"] = json!({"count": all.len(), "sha256": sha.unwrap_or_else(|| hz_index::list_sha256(&all))});
        json!([{"ident": "ann/tex", "releases": [r]}])
    };
    let done = || e.b.transfers_list().iter().filter(|t| t.state == TransferState::Done).count();

    // the hash of another list: the download is not what moderators reviewed
    serve_index(&e, 1, short(Some("a".repeat(64))), LIVE);
    e.b.index_refresh().unwrap();
    ticket_for(&e, "ann/tex", "1.0.0", &pack);
    e.b.catalog_install("ann/tex", Some("1.0.0")).unwrap();
    wait_until("the refusal", || e.b.transfers_list().iter().any(|t| t.state == TransferState::Failed));
    assert!(e.b.library_list().unwrap().is_empty());

    serve_index(&e, 2, short(None), LIVE);
    e.b.index_refresh().unwrap();
    e.b.catalog_install("ann/tex", Some("1.0.0")).unwrap();
    wait_until("the install", || done() == 1);
    e.b.library_set_enabled("ann/tex", true).unwrap();
    let mods = e.b.enabled_plan_mods().unwrap();
    e.b.verify_before_launch(&mods).unwrap();
    e.b.verify_before_launch(&mods).unwrap();

    let data = e.b.staged_dir("ann/tex", "1.0.0").join("files/data.bin");
    std::fs::write(&data, b"corrupted").unwrap();
    assert!(e.b.verify_before_launch(&mods).is_err());
    e.b.library_repair("ann/tex").unwrap();
    wait_until("the repair", || e.b.transfers_list().iter().all(|t| t.state == TransferState::Done));
    e.b.verify_before_launch(&mods).unwrap();
    std::fs::write(e.b.staged_dir("ann/tex", "1.0.0").join("files/extra.dll"), b"MZ").unwrap();
    assert!(e.b.verify_before_launch(&mods).is_err(), "a file added next to the reviewed ones");
}

#[test]
fn a_swapped_dll_is_caught_even_with_its_old_size_and_time() {
    let e = Env::new();
    let p = PackFolder::new("ann/plug", "1.0.0").file("native/plug.dll", b"MZ reviewed").place("native/plug.dll", Some("game:/horizon/plugins/plug.dll"));
    let pack = e.pack(p, "ann_plug-1.0.0.hzpack");
    e.b.library_install_from_file(pack.to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/plug", true).unwrap();
    serve_index(&e, 1, json!([{"ident": "ann/plug", "releases": [release(&e, "1.0.0", &pack)]}]), LIVE);
    e.b.index_refresh().unwrap();
    let mods = e.b.enabled_plan_mods().unwrap();
    e.b.verify_before_launch(&mods).unwrap();

    let dll = e.b.staged_dir("ann/plug", "1.0.0").join("native/plug.dll");
    let when = std::fs::metadata(&dll).unwrap().modified().unwrap();
    std::fs::write(&dll, b"MZ swappedX").unwrap(); // same length
    std::fs::File::options().write(true).open(&dll).unwrap().set_modified(when).unwrap();
    let err = e.b.verify_before_launch(&mods).unwrap_err();
    assert!(err.message.contains("native/plug.dll"), "{err}");
}

#[test]
fn an_older_offered_version_runs_instead_of_a_withdrawn_or_revoked_newer_one() {
    let e = Env::new();
    let mk = |rev: &str, body: &[u8]| e.pack(PackFolder::new("ann/one", rev).file("f.bin", body).place("f.bin", Some("game:/horizon/a.cfg")), &format!("one-{rev}.hzpack"));
    let (p12, p14) = (mk("1.2.0", b"12"), mk("1.4.0", b"14"));
    let r12 = release(&e, "1.2.0", &p12);
    let mut r14 = release(&e, "1.4.0", &p14);
    r14["withdrawn"] = json!(true);
    serve_index(&e, 1, json!([{"ident": "ann/one", "releases": [r12.clone(), r14.clone()]}]), LIVE);
    e.b.index_refresh().unwrap();
    e.b.library_install_from_file(p14.to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/one", true).unwrap();
    let m = e.b.library_list().unwrap().remove(0);
    assert_eq!((m.rev.as_str(), m.withdrawn, m.offered_rev.as_deref()), ("1.4.0", true, Some("1.2.0")), "the withdrawn copy keeps working, and the offered version is named");

    // Getting the offered version switches to it (issue 64), without a pin.
    e.b.library_install_from_file(p12.to_str().unwrap()).unwrap();
    let m = e.b.library_list().unwrap().remove(0);
    assert_eq!((m.rev.as_str(), m.withdrawn, m.enabled, m.pinned_rev.clone()), ("1.2.0", false, true, None));

    // Revoked instead (issue 50): the safe version still runs and the mod stays on.
    r14["withdrawn"] = json!(false);
    r14["revoked"] = json!({"at": "2027-01-14T00:00:00Z", "reason": "malware"});
    serve_index(&e, 2, json!([{"ident": "ann/one", "releases": [r12, r14]}]), LIVE);
    e.b.index_refresh().unwrap();
    let m = e.b.library_list().unwrap().remove(0);
    assert_eq!((m.rev.as_str(), m.revoked.clone(), m.enabled), ("1.2.0", None, true));
    assert_eq!(m.other_revs, vec!["1.4.0".to_owned()]);
}

#[test]
fn the_preview_after_a_modded_launch_does_not_call_the_launchers_own_files_originals() {
    let e = Env::new();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    assert!(e.game.join("horizon/a.cfg").exists());
    let p = e.b.apply_preview(LaunchMode::Modded).unwrap();
    assert!(!p.warnings.iter().any(|w| w.contains("backed up")), "{:?}", p.warnings);
}

fn sign_in_as(e: &Env, handle: &str) {
    for (k, v) in [("account.token", format!("tok-{handle}")), ("account.handle", handle.to_owned()), ("account.verified", e.b.now().to_string())] {
        e.b.set_kv(k, &v).unwrap();
    }
}

#[test]
fn a_suspended_account_still_sees_what_everyone_can() {
    let e = Env::new();
    sign_in_as(&e, "ann");
    let suspended = "This account is suspended, so the server refuses its requests.";
    for path in ["discover", "mods/ann/tide", "me/security"] {
        e.api.on(path, Err(crate::error::invalid(suspended)));
        e.api.on(&format!("guest {path}"), Ok(json!({"ident": "ann/tide"}).to_string()));
    }
    assert!(e.b.catalog_discover().is_ok());
    assert!(e.b.catalog_detail("ann/tide").is_ok());
    assert!(matches!(e.b.account_get(), super::dto::Account::Member { suspended: true, .. }), "and is still told about it");
    assert!(e.b.account_security().is_err(), "what belongs to the account stays refused");
}

#[test]
fn a_suspended_account_is_told_and_cannot_start_a_project_until_the_server_lets_it_back() {
    let e = Env::new();
    sign_in_as(&e, "ann");
    let suspended = "This account is suspended, so the server refuses its requests. Think this is a mistake? Sign out and sign in again: the page in your browser has a form to ask for another look.";
    e.api.on("me/security", Err(crate::error::invalid(suspended)));
    assert!(e.b.account_security().is_err());
    assert!(matches!(e.b.account_get(), super::dto::Account::Member { suspended: true, .. }), "still signed in (installed mods keep working), but suspended");
    assert!(!e.events("account").is_empty(), "the app is told at once");

    e.api.on("creator/projects", Ok(json!({"items": []}).to_string()));
    let err = e.b.workshop_create_project("Tide", "ann/tide", false).unwrap_err();
    assert!(err.message.contains("suspended"), "{err}");
    assert!(e.b.workshop_projects().unwrap().iter().all(|p| p.ident != "ann/tide"), "nothing was created on this PC");

    // The team lifts it: the next answer clears it.
    e.api.on("me/security", Ok(json!({"level": "standard", "passkeys": [], "sessions": []}).to_string()));
    e.b.account_security().unwrap();
    assert!(matches!(e.b.account_get(), super::dto::Account::Member { suspended: false, .. }));
    e.b.workshop_create_project("Tide", "ann/tide", false).unwrap();

    // Signing out forgets it, so the next account on this PC doesn't inherit it.
    e.api.on("me/security", Err(crate::error::invalid(suspended)));
    let _ = e.b.account_security();
    sign_in_as(&e, "bob");
    e.b.account_sign_out().unwrap();
    sign_in_as(&e, "bob");
    assert!(matches!(e.b.account_get(), super::dto::Account::Member { suspended: false, .. }));
}

#[test]
fn on_a_shared_pc_the_workshop_lists_only_the_signed_in_accounts_projects() {
    let e = Env::new();
    sign_in_as(&e, "ann");
    e.api.on("creator/projects", Ok(json!({"items": [{"ident": "ann/live", "title": "Live", "versions": []}]}).to_string()));
    e.b.workshop_create_project("Draft", "ann/draft", false).unwrap();
    let ann: Vec<String> = e.b.workshop_projects().unwrap().into_iter().map(|p| p.ident).collect();
    assert!(ann.contains(&"ann/draft".to_owned()) && ann.contains(&"ann/live".to_owned()), "{ann:?}");

    sign_in_as(&e, "bob");
    e.api.on("creator/projects", Ok(json!({"items": []}).to_string()));
    e.b.workshop_create_project("Mine", "bob/mine", false).unwrap();
    let bob: Vec<String> = e.b.workshop_projects().unwrap().into_iter().map(|p| p.ident).collect();
    assert_eq!(bob, vec!["bob/mine".to_owned()], "not ann's draft");

    // Offline, the last list the server gave (ann's, cached) isn't shown to bob either.
    sign_in_as(&e, "ann");
    e.api.on("creator/projects", Ok(json!({"items": [{"ident": "ann/live", "title": "Live", "versions": []}]}).to_string()));
    e.b.workshop_projects().unwrap();
    sign_in_as(&e, "bob");
    e.api.on("creator/projects", Err(crate::error::offline("Can't reach the HorizonMods server")));
    let bob: Vec<String> = e.b.workshop_projects().unwrap().into_iter().map(|p| p.ident).collect();
    assert_eq!(bob, vec!["bob/mine".to_owned()]);
}

#[test]
fn a_name_the_creator_deleted_is_refused_when_starting_a_project_not_at_publish() {
    let e = Env::new();
    sign_in_as(&e, "ann");
    e.api.on("creator/projects", Ok(json!({"items": [], "deleted": [{"ident": "ann/old", "deletedAt": "2027-01-15T00:00:00Z", "freeAt": "2027-02-14T00:00:00Z"}]}).to_string()));
    let err = e.b.workshop_create_project("Old", "ann/old", false).unwrap_err();
    assert!(err.message.contains("held until 2027-02-14"), "{err}");
    e.b.workshop_create_project("New", "ann/new", false).unwrap();
}

#[test]
fn a_pack_with_a_private_key_is_refused_unless_the_key_is_left_out() {
    let e = Env::new();
    let folder = e.scratch.path().join("keyproj");
    std::fs::create_dir_all(folder.join("assets")).unwrap();
    std::fs::create_dir_all(folder.join("notes")).unwrap();
    std::fs::write(folder.join("assets/fog.bin"), b"fog").unwrap();
    std::fs::write(folder.join("id_ed25519"), b"not even a real key").unwrap();
    std::fs::write(folder.join("notes/deploy.txt"), b"-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXk\n-----END OPENSSH PRIVATE KEY-----\n").unwrap();
    let manifest = PackFolder::new("ann/keyproj", "0.1.0").file("assets/fog.bin", b"").place("assets/fog.bin", Some("game:/horizon/assets/fog.bin")).manifest();
    let build = |exclude: &[&str]| e.b.workshop_build_pack(folder.to_str().unwrap(), &manifest, &exclude.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    let err = build(&[]).unwrap_err();
    assert!(err.message.starts_with("id_ed25519 looks like a private key"), "by its name: {err}");
    let err = build(&["id_ed25519"]).unwrap_err();
    assert!(err.message.starts_with("notes/deploy.txt looks like a private key"), "by its contents: {err}");
    let built = build(&["id_ed25519", "notes/"]).unwrap();
    assert_eq!(built.file_count, 2, "fog.bin and pack.json");
    assert!(!e.b.dirs.builds.join("keyproj-0.1.0.hzpack").exists() || built.path.ends_with("keyproj-0.1.0.hzpack"));
}

#[test]
fn every_pack_json_problem_is_named_with_its_field() {
    let e = Env::new();
    let folder = e.scratch.path().join("badproj");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("f.bin"), b"x").unwrap();
    let mut manifest = PackFolder::new("ann/badproj", "0.1.0").file("f.bin", b"").place("f.bin", Some("game:/horizon/f.bin")).manifest();
    manifest["place"][0]["dest"] = json!("C:/Windows/f.bin");
    manifest["rev"] = json!("one");
    let err = e.b.workshop_build_pack(folder.to_str().unwrap(), &manifest, &[]).unwrap_err();
    assert!(err.message.starts_with("pack.json has 2 problems."), "{err}");
    assert!(err.message.contains("place[0].dest: must be null or start with game:/horizon/"), "{err}");
    assert!(err.message.contains("rev: "), "{err}");

    let one = vec![hz_pack::PackIssue { code: "x", path: "credits.1.who".into(), message: "is required".into(), review: false }];
    assert_eq!(super::workshop::describe_issues(&one), "pack.json has a problem. credits[1].who: is required");
}

#[test]
fn a_version_in_review_or_sent_back_can_be_deleted_by_its_creator() {
    let e = Env::new();
    for (k, v) in [("account.token", "tok"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    e.api.on("creator/projects", Ok(json!({"items": [{"ident": "ann/proj", "title": "Proj", "versions": []}]}).to_string()));
    e.b.workshop_delete_version("ann/proj", "0.1.0").unwrap();
    assert!(lock(&e.api.seen).iter().any(|s| s.starts_with("DELETE ") && s.ends_with("/creator/projects/proj/versions/0.1.0")), "{:?}", lock(&e.api.seen));
    assert!(e.b.workshop_delete_version("bob/proj", "0.1.0").is_err(), "only your own");
    assert!(e.b.workshop_delete_version("ann/proj", "../x").is_err());
}

#[test]
fn publish_tokens_are_asked_for_your_own_mod_only() {
    let e = Env::new();
    for (k, v) in [("account.token", "tok"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    e.api.on("publish-tokens", Ok(json!({"items": [{"id": "ab-12", "name": "ci"}], "token": "hzp_x"}).to_string()));
    assert_eq!(e.b.workshop_tokens("ann/proj").unwrap()[0]["name"], "ci");
    assert_eq!(e.b.workshop_create_token("ann/proj", " ci ", 30).unwrap()["token"], "hzp_x");
    e.b.workshop_revoke_token("ann/proj", "ab-12").unwrap();
    assert!(lock(&e.api.seen).iter().any(|s| s.starts_with("DELETE ") && s.ends_with("/creator/projects/proj/publish-tokens/ab-12")), "{:?}", lock(&e.api.seen));
    assert!(e.b.workshop_tokens("bob/proj").is_err(), "only your own");
    assert!(e.b.workshop_create_token("bob/proj", "ci", 30).is_err());
    assert!(e.b.workshop_revoke_token("ann/proj", "../x").is_err());
}

#[test]
fn a_changelog_can_be_changed_and_the_comment_badges_come_through() {
    let e = Env::new();
    for (k, v) in [("account.token", "tok"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    e.api.on("changelog", Ok(json!({}).to_string()));
    e.api.on("creator/seen", Ok(String::new()));
    e.api.on("creator/projects", Ok(json!({"items": [
        {"ident": "ann/proj", "title": "P", "newComments": 3, "openBugs": 1, "versions": [{"rev": "1.0.0", "channel": "release", "status": "published", "changelog": "Old.", "pendingChangelog": "New.", "changelogRejected": null}]},
        {"ident": "ann/older", "title": "O", "versions": [{"rev": "1.0.0", "channel": "release", "status": "published", "changelog": "Old."}]}
    ]}).to_string()));
    let all = e.b.workshop_projects().unwrap();
    let p = all.iter().find(|p| p.ident == "ann/proj").unwrap();
    assert_eq!((p.new_comments, p.open_bugs), (3, 1));
    assert_eq!((p.versions[0].changelog.as_deref(), p.versions[0].pending_changelog.as_deref()), (Some("Old."), Some("New.")));
    assert_eq!(all.iter().find(|p| p.ident == "ann/older").unwrap().versions[0].changelog, None, "an older server cannot take a change");
    e.b.workshop_set_changelog("ann/proj", "1.0.0", "New.").unwrap();
    e.b.workshop_comments_seen("ann/proj").unwrap();
    let seen = lock(&e.api.seen).clone();
    assert!(seen.iter().any(|s| s.starts_with("PUT ") && s.ends_with("/creator/projects/proj/versions/1.0.0/changelog")), "{seen:?}");
    assert!(seen.iter().any(|s| s.starts_with("POST ") && s.ends_with("/creator/seen/ann/proj")), "{seen:?}");
    assert!(e.b.workshop_set_changelog("bob/proj", "1.0.0", "x").is_err(), "only your own");
    assert!(e.b.workshop_set_changelog("ann/proj", "../x", "x").is_err());
}

#[test]
fn a_page_text_waiting_for_review_or_turned_down_shows_on_the_project() {
    let e = Env::new();
    for (k, v) in [("account.token", "tok"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    e.api.on("creator/projects", Ok(json!({"items": [
        {"ident": "ann/waiting", "title": "Waiting", "versions": [], "description": "Old.", "pendingDescription": "New text.", "descriptionRejected": null},
        {"ident": "ann/refused", "title": "Refused", "versions": [], "description": "Old.", "pendingDescription": null, "descriptionRejected": "Keep it friendly."},
        {"ident": "ann/plain", "title": "Plain", "versions": []}
    ]}).to_string()));
    let all = e.b.workshop_projects().unwrap();
    let get = |id: &str| all.iter().find(|p| p.ident == id).unwrap().clone();
    assert_eq!(get("ann/waiting").pending_description.as_deref(), Some("New text."));
    assert_eq!(get("ann/refused").description_rejected.as_deref(), Some("Keep it friendly."));
    assert_eq!((get("ann/plain").pending_description, get("ann/plain").description_rejected), (None, None), "an older server sends neither");
    // the UI reads them as camelCase
    let v = serde_json::to_value(get("ann/waiting")).unwrap();
    assert_eq!(v["pendingDescription"], json!("New text."));
    assert_eq!(v["description"], json!("Old.")); // what players read, needed to take the change back

    // sending a text refreshes the projects, so the Workshop shows it as waiting at once
    let before = e.events("workshop").len();
    e.b.workshop_set_description("ann/plain", "Hello.").unwrap();
    assert!(lock(&e.api.seen).iter().any(|s| s.starts_with("PATCH ") && s.ends_with("/creator/projects/plain")), "{:?}", lock(&e.api.seen));
    assert!(e.events("workshop").len() > before, "the Workshop hears about it");
}

#[test]
fn decisions_of_the_team_can_be_read_and_asked_about() {
    let e = Env::new();
    assert!(e.b.account_decisions().is_err(), "needs an account");
    for (k, v) in [("account.token", "tok"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    e.api.on("me/decisions", Ok(json!({"items": [{"kind": "action", "ref": "a1", "what": "Your bio was removed", "reason": "Rude", "at": "2026-12-20T10:00:00Z", "appeal": null}]}).to_string()));
    assert_eq!(e.b.account_decisions().unwrap()[0]["ref"], "a1");
    assert!(e.b.account_appeal("action", "a1", " too short ").is_err());
    e.api.on("me/appeals", Ok("{}".into()));
    e.b.account_appeal("action", "a1", "Please look at it again").unwrap();
}

/// The window's first screen asks for the library, the sequence and the loadouts at the same time.
#[test]
fn the_first_loadout_is_made_once_when_many_ask_for_it_together() {
    for _ in 0..20 {
        let t = Env::new();
        let (b, start) = (&t.b, std::sync::Barrier::new(8));
        std::thread::scope(|s| {
            let all: Vec<_> = (0..8).map(|_| s.spawn(|| { start.wait(); b.active_loadout().map(|l| l.id) })).collect();
            let ids: Vec<_> = all.into_iter().map(|h| h.join().unwrap().unwrap()).collect();
            assert!(ids.iter().all(|i| *i == ids[0]), "{ids:?}");
        });
    }
}

#[test]
fn a_restore_that_was_cut_off_is_finished_or_taken_back_at_the_next_start() {
    let e = Env::new();
    let dir = saves_folder(&e);
    e.b.saves_set(dir.to_str().unwrap(), 5).unwrap();
    let (new, old) = (dir.with_file_name(format!("{}.hz-new-1700000000-1", dir.file_name().unwrap().to_str().unwrap())), dir.with_file_name(format!("{}.hz-old-1700000000-1", dir.file_name().unwrap().to_str().unwrap())));
    let folder = |p: &Path, text: &str| {
        std::fs::create_dir_all(p).unwrap();
        std::fs::write(p.join("save"), text).unwrap();
    };
    let read = |p: &Path| std::fs::read_to_string(p.join("save")).unwrap();

    // between the two renames: the copy is complete, so it goes in
    std::fs::remove_dir_all(&dir).unwrap();
    folder(&new, "copy");
    folder(&old, "before");
    e.b.recover_saves();
    assert_eq!(read(&dir), "copy");
    assert!(!new.exists() && !old.exists());
    assert_eq!(e.b.notices_unread().unwrap().iter().filter(|n| n.kind == "saves").count(), 1);

    // only the old folder is left: it goes back
    std::fs::rename(&dir, &old).unwrap();
    e.b.recover_saves();
    assert_eq!(read(&dir), "copy");

    // while the copy was being written: the saves were never touched, the half copy goes
    folder(&new, "half");
    e.b.recover_saves();
    assert!(read(&dir) == "copy" && !new.exists());

    // the game made a new folder meanwhile: nothing is deleted
    folder(&new, "copy");
    folder(&old, "before");
    e.b.recover_saves();
    assert_eq!((read(&dir), read(&new), read(&old)), ("copy".into(), "copy".into(), "before".into()));

    // a folder that only looks alike is not ours
    let other = dir.with_file_name(format!("{}.hz-old-mine", dir.file_name().unwrap().to_str().unwrap()));
    std::fs::remove_dir_all(&new).unwrap();
    folder(&other, "mine");
    e.b.recover_saves();
    assert!(other.exists() && !old.exists());
}

#[test]
fn the_app_does_not_restart_for_an_update_while_the_game_runs_or_a_port_is_installed() {
    let e = Env::new();
    e.b.ready_to_restart().unwrap();
    {
        let _port = e.b.one_port_at_a_time().unwrap();
        assert!(e.b.ready_to_restart().unwrap_err().message.contains("port"));
    }
    *lock(&e.procs.0) = vec!["Game.exe".into()];
    assert!(e.b.ready_to_restart().unwrap_err().message.contains("Close the game"));
}

#[test]
fn only_an_exact_copy_of_a_reviewed_release_is_called_clean() {
    let e = Env::new();
    let pack = e.pack(PackFolder::new("ann/one", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/f")), "one.hzpack");
    e.b.library_install_from_file(pack.to_str().unwrap()).unwrap();
    assert_eq!(e.b.library_list().unwrap()[0].scan, "unscanned");
    reviewed(&e, "ann/one", "1.0.0", &pack);
    let m = e.b.library_list().unwrap().remove(0);
    assert_eq!((m.review, m.scan), ("reviewed", "clean"));
}

#[test]
fn a_port_download_reports_how_far_it_is_and_stops_when_asked() {
    let e = Env::new();
    let exe = vec![7u8; 600 * 1024];
    let url = fake_release(&e, &[("Port-Launcher.exe", exe.clone(), Some(sha(&exe)))]);
    e.b.ports_cancel(); // a stop from before belongs to an earlier download
    e.b.ports_install("Ann Port", &url, false).unwrap();
    let told: Vec<Value> = lock(&e.rec.0).iter().filter(|(n, _)| n == "portInstall").map(|(_, v)| v.clone()).collect();
    assert_eq!(told.last().unwrap(), &json!({ "done": exe.len(), "total": exe.len() }));

    // stopped at the first message, with most of the file still to come
    struct Stop(Mutex<std::sync::Weak<Backend>>);
    impl Notifier for Stop {
        fn emit(&self, event: &str, _: Value) {
            if event == "portInstall" && let Some(b) = lock(&self.0).upgrade() {
                b.ports_cancel();
            }
        }
    }
    let stop = Arc::new(Stop(Mutex::new(std::sync::Weak::new())));
    let e2 = Env::new();
    let url = fake_release(&e2, &[("Port-Launcher.exe", exe.clone(), Some(sha(&exe)))]);
    let root = e2.scratch.path().join("second");
    let mut deps = Deps::system(stop.clone()).unwrap();
    deps.api = e2.api.clone();
    deps.http = e2.http.clone();
    deps.procs = e2.procs.clone();
    let b = Backend::open(&root, deps).unwrap();
    *lock(&stop.0) = Arc::downgrade(&b);
    let err = b.ports_install("Ann Port", &url, false).unwrap_err();
    assert!(crate::error::user_message(&err).contains("stopped"), "{err:?}");
    assert!(b.ports_installed().is_empty() && b.launcher_get().exe.is_empty());
    let left = walk(&root.join("ports"));
    assert!(left.is_empty(), "nothing of the download stays: {left:?}");
}

/// Every file below a folder.
fn walk(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().flat_map(|e| if e.path().is_dir() { walk(&e.path()) } else { vec![e.path()] }).collect()
}

#[test]
fn a_needed_mod_in_a_version_outside_the_range_is_named_and_stops_the_launch() {
    let e = Env::new();
    let add = |f: PackFolder, name: &str| { let p = e.pack(f.file("f", b"1").place("f", Some(&format!("game:/horizon/{name}"))), name); e.b.library_install_from_file(p.to_str().unwrap()).unwrap(); };
    add(PackFolder::new("ann/lib", "1.0.0"), "lib1.hzpack");
    add(PackFolder::new("bob/car", "1.0.0").field("needs", json!([{ "ident": "ann/lib", "range": "^2.0.0" }])), "car.hzpack");
    e.b.library_set_enabled("ann/lib", true).unwrap();
    e.b.library_set_enabled("bob/car", true).unwrap();
    let car = e.b.library_list().unwrap().into_iter().find(|m| m.ident == "bob/car").unwrap();
    assert_eq!((car.needs_other[0].have.as_str(), car.needs_other[0].range.as_str()), ("1.0.0", "^2.0.0"));
    let err = e.b.apply_preview(LaunchMode::Modded).unwrap_err().message;
    assert!(err.contains("ann/lib in version ^2.0.0") && err.contains("1.0.0"), "{err}");
    // a test version counts as the version it leads to
    add(PackFolder::new("ann/lib", "2.1.0-beta.1"), "lib2.hzpack");
    assert!(e.b.library_list().unwrap().iter().all(|m| m.needs_other.is_empty()));
    e.b.apply_preview(LaunchMode::Modded).unwrap();
}

#[test]
fn a_reset_names_the_game_folder_that_is_not_there() {
    let e = Env::new();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    let away = e.game.with_extension("unplugged");
    std::fs::rename(&e.game, &away).unwrap();
    assert_eq!(e.b.reset_to_stock().unwrap().len(), 1);
    std::fs::rename(&away, &e.game).unwrap();
    assert!(e.b.reset_to_stock().unwrap().is_empty());
    assert!(!e.game.join("horizon/a.cfg").exists());
}

#[test]
fn the_report_holds_the_latest_messages_without_the_home_folder() {
    let e = Env::new();
    let home = std::env::home_dir().unwrap().display().to_string();
    e.b.notice("files", &format!("something in {home}/games\nbroke"));
    let text = e.b.report_text();
    assert!(text.starts_with("HorizonMods ") && text.contains("files: something in ~/games broke"), "{text}");
    assert!(!text.contains(&home));
}

#[cfg(unix)]
#[test]
fn links_in_a_mod_folder_are_named_and_left_out() {
    let e = Env::new();
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("tex")).unwrap();
    std::fs::write(dir.path().join("tex/a.dds"), b"x").unwrap();
    std::os::unix::fs::symlink("/etc", dir.path().join("elsewhere")).unwrap();
    let raw = dir.path().to_str().unwrap();
    let scan = e.b.workshop_scan_folder(raw).unwrap();
    assert_eq!((scan.files, scan.links), (vec!["tex/a.dds".to_owned()], vec!["elsewhere".to_owned()]));
    let manifest = json!({"ident": "ann/one", "title": "One", "rev": "1.0.0", "blurb": "By ann.", "credits": [{"who": "ann", "role": "author"}], "licence": "MIT", "class": "asset",
        "target": {"game": "horizon", "builds": ["1.0.0.0"]}, "place": [{"src": "tex/", "dest": "game:/horizon/tex/"}]});
    assert_eq!(e.b.workshop_build_pack(raw, &manifest, &[]).unwrap().file_count, 2, "pack.json and the texture");
}

#[test]
fn a_damaged_library_comes_back_from_the_copy_without_the_sign_in() {
    let e = Env::new();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    let Env { root, scratch, rec, api, http, procs, spawner, b, .. } = e;
    b.vault().set_setting(super::account::TOKEN_KEY, "secret-token").unwrap();
    wait_until("background threads", || Arc::strong_count(&b) == 1);
    drop(b);
    let b = open(&root, scratch.path(), &rec, &api, &http, &procs, &spawner); // a start writes the copy
    wait_until("background threads", || Arc::strong_count(&b) == 1);
    drop(b);
    let copy = std::fs::read(root.join("vault.copy.db")).unwrap();
    assert!(!copy.windows(12).any(|w| w == b"secret-token"));
    for ext in ["db-wal", "db-shm"] {
        let _ = std::fs::remove_file(root.join("vault").with_extension(ext));
    }
    std::fs::write(root.join("vault.db"), b"this is not a database").unwrap();
    let b = open(&root, scratch.path(), &rec, &api, &http, &procs, &spawner);
    assert_eq!(b.library_list().unwrap().len(), 1);
    assert!(b.vault().notices(false).unwrap().iter().any(|n| n.body.contains("Your library is back")));
}

#[test]
fn a_game_this_system_cannot_start_is_refused_before_its_folder_is_changed() {
    let e = Env::new();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    let before = e.snapshot();
    e.spawner.cannot_start.store(true, std::sync::atomic::Ordering::SeqCst);
    let said = crate::error::user_message(&e.b.launch(LaunchMode::Modded).unwrap_err());
    assert!(said.contains("needs something to run it"), "{said}");
    assert_eq!(e.snapshot(), before);
}

#[test]
fn the_pushed_pack_is_compared_with_the_built_one() {
    let e = Env::new();
    let dir = tempfile::tempdir().unwrap();
    let git = |at: &Path, args: &[&str]| {
        let ok = std::process::Command::new("git").arg("-C").arg(at).args(["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", "-c", "init.defaultBranch=main"]).args(args).output().unwrap();
        assert!(ok.status.success(), "{args:?}: {}", String::from_utf8_lossy(&ok.stderr));
    };
    let (repo, remote) = (dir.path().join("repo"), dir.path().join("remote.git"));
    let url = remote.to_str().unwrap().replace('\\', "/"); // a config with "\\\\" in it is refused (`stays_inside`)
    std::fs::create_dir_all(repo.join("packs")).unwrap();
    git(dir.path(), &["init", "-q", "--bare", "remote.git"]);
    git(&repo, &["init", "-q"]);
    let pack = repo.join("packs/a-1.0.0.hzpack");
    std::fs::write(&pack, b"one").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "pack"]);
    git(&repo, &["push", "-q", "-u", &url, "HEAD:main"]);
    git(&repo, &["remote", "add", "origin", &url]);
    git(&repo, &["fetch", "-q", "origin"]);
    git(&repo, &["branch", "-q", "--set-upstream-to=origin/main"]);
    let ask = |path: &str| e.b.workshop_pack_pushed(repo.to_str().unwrap(), None, path, pack.to_str().unwrap()).unwrap();
    assert_eq!(super::workshop::pack_pushed(&repo.canonicalize().unwrap(), None, "packs/a-1.0.0.hzpack", &pack), Ok(true));
    assert_eq!(ask("packs/a-1.0.0.hzpack"), Some(true));
    assert_eq!(ask("packs/other.hzpack"), Some(false));
    std::fs::write(&pack, b"two").unwrap();
    assert_eq!(ask("packs/a-1.0.0.hzpack"), Some(false), "built again, not pushed");
}

#[test]
fn the_first_answer_about_the_game_waits_for_the_first_look() {
    let Env { root, scratch, rec, api, http, procs, spawner, b, .. } = Env::new();
    wait_until("background threads", || Arc::strong_count(&b) == 1);
    drop(b);
    let b = open(&root, scratch.path(), &rec, &api, &http, &procs, &spawner);
    assert!(b.game_status().installs.is_empty(), "nobody has looked yet");
    assert_eq!(b.game_status_found().installs.len(), 1);
}

#[test]
fn the_folder_above_the_game_will_do_when_there_is_one_game_in_it() {
    let e = Env::new();
    let games = e.scratch.path().join("Games");
    let put = |dir: PathBuf| {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Game.exe"), b"MZ").unwrap();
        std::fs::OpenOptions::new().write(true).open(dir.join("Game.exe")).unwrap().set_len(51 << 20).unwrap();
        dir
    };
    let mine = put(games.join("the game"));
    std::fs::create_dir_all(games.join("something else")).unwrap();
    let s = e.b.add_game_folder(games.to_str().unwrap()).unwrap();
    let active = s.installs.iter().find(|i| Some(&i.id) == s.active_id.as_ref()).unwrap();
    assert_eq!(Path::new(&active.path).file_name(), mine.file_name());
    put(games.join("copies/second"));
    let said = crate::error::user_message(&e.b.add_game_folder(games.to_str().unwrap()).unwrap_err());
    assert!(said.contains("more than one game") && said.contains("second"), "{said}");
}

#[test]
fn shared_codes_are_listed_and_a_set_can_be_kept_as_a_loadout() {
    let e = Env::new();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    assert!(e.b.loadouts_shared().is_err(), "a guest has none");
    for (k, v) in [("account.token", "tok"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    e.api.on("me/bundles", Ok(json!({"items": [{"code": "DUSK23", "title": "Night", "unlisted": true, "mods": [{"ident": "ann/one", "title": "One"}]}, {"code": "LSTD23", "title": "Listed", "unlisted": false, "mods": []}]}).to_string()));
    let list = e.b.loadouts_shared().unwrap();
    assert_eq!(list.iter().map(|c| (c.code.as_str(), c.mods.clone())).collect::<Vec<_>>(), vec![("DUSK23", vec!["One".to_owned()])]);

    let idents = vec!["ann/one".to_owned(), "bob/gone".to_owned()];
    let made = e.b.loadouts_from("Night", &idents).unwrap();
    assert_eq!((made.name.as_str(), made.active, made.enabled_count, made.missing.clone()), ("Night", false, 1, vec!["bob/gone".to_owned()]));
    assert_eq!(e.b.loadouts_from("Night", &idents).unwrap().name, "Night (2)");
    assert!(e.b.loadouts_from("Night", &["../x".to_owned()]).is_err());
}

#[test]
fn a_shared_loadout_sends_what_is_on_and_names_what_is_left_out() {
    let e = Env::new();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    e.mod_on("ann/two", "1.0.0", "b.cfg");
    let id = e.b.loadouts_list().unwrap()[0].id.clone();
    assert!(e.b.library_list().unwrap().iter().all(|m| m.size > 0), "each mod has a size on disk");
    assert!(e.b.loadouts_share(&id).is_err(), "a guest cannot share");
    for (k, v) in [("account.token", "tok"), ("account.handle", "ann"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    assert!(e.b.loadouts_share("999").is_err());
    let empty = e.b.loadouts_create("Empty").unwrap();
    assert!(e.b.loadouts_share(&empty.id).unwrap_err().message.contains("no mod switched on"));
    // a file from elsewhere is not a published release (this build checks the signed list and has none that names it)
    let refused = e.b.loadouts_share(&id).unwrap_err().message;
    assert!(refused.contains("Nothing to share") && refused.contains("not a published release"), "{refused}");
    assert!(!lock(&e.api.seen).iter().any(|s| s.ends_with("/bundles")), "nothing is sent");

    let installed = e.b.vault().installed().unwrap(); // the lock is let go before the loop writes
    for mut m in installed {
        if m.ident == "ann/one" {
            m.source = hz_vault::Source::Platform;
            e.b.vault().upsert_installed(&m).unwrap();
        }
    }
    e.api.on("bundles", Ok(json!({"code": "DUSK23", "idents": ["ann/one"], "skipped": [], "over": []}).to_string()));
    let shared = e.b.loadouts_share(&id).unwrap();
    assert_eq!((shared.code.as_str(), shared.link.as_str()), ("DUSK23", "horizon://bundle/DUSK23"));
    assert_eq!((shared.shared.len(), shared.left_out.len()), (1, 1));
    e.api.on("bundles", Ok(json!({"code": "DUSK23", "idents": [], "skipped": ["ann/one"], "over": []}).to_string()));
    assert!(e.b.loadouts_share(&id).unwrap().left_out.iter().any(|m| m.why == "not published on HorizonMods"));
    assert!(e.b.loadouts_unshare("../me").is_err());
    e.api.on("bundles/DUSK23", Ok("{}".into()));
    e.b.loadouts_unshare("dusk23").unwrap();
    assert!(lock(&e.api.seen).iter().any(|s| s.starts_with("DELETE ") && s.ends_with("/bundles/DUSK23")));
}

#[test]
fn choosing_the_folder_to_protect_copies_it_at_once_and_that_copy_is_never_pruned() {
    let e = Env::new();
    let dir = saves_folder(&e);
    let s = e.b.saves_protect(dir.to_str().unwrap()).unwrap();
    assert_eq!(s.snapshots.len(), 1);
    assert_eq!(e.b.saves_protect(dir.to_str().unwrap()).unwrap().snapshots.len(), 1, "the same progress is not kept twice");
    let first = s.snapshots[0].id.clone();
    e.b.saves_set(dir.to_str().unwrap(), 1).unwrap();
    for n in 0..3 {
        std::fs::write(dir.join("slot1/save.dat"), vec![b'x'; 10 + n]).unwrap();
        e.b.snapshot_before_launch();
    }
    assert!(e.b.saves_get().unwrap().snapshots.iter().any(|c| c.id == first));
}

#[test]
fn dropped_saves_become_a_copy_and_the_game_folder_is_not_touched() {
    let e = Env::new();
    let dir = saves_folder(&e);
    e.b.saves_set(dir.to_str().unwrap(), 5).unwrap();
    let other = e.scratch.path().join("from-old-pc");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("save.dat"), b"old pc").unwrap();
    let s = e.b.saves_import(other.to_str().unwrap()).unwrap();
    assert_eq!(s.snapshots.len(), 1);
    assert_eq!(std::fs::read(dir.join("slot1/save.dat")).unwrap(), b"first", "nothing is written into the game's folder");

    let zip = e.scratch.path().join("saves.zip");
    let mut w = zip::ZipWriter::new(std::fs::File::create(&zip).unwrap());
    w.start_file("MySaves/a.sav", zip::write::SimpleFileOptions::default()).unwrap();
    std::io::Write::write_all(&mut w, b"zipped").unwrap();
    w.finish().unwrap();
    let s = e.b.saves_import(zip.to_str().unwrap()).unwrap();
    assert_eq!(s.snapshots.len(), 2);
    e.b.snapshot_restore(&s.snapshots[0].id).unwrap();
    assert_eq!(std::fs::read(dir.join("a.sav")).unwrap(), b"zipped", "the one folder in the archive is unwrapped");

    for bad in ["relative", e.scratch.path().join("nothing").to_str().unwrap(), dir.join("a.sav").to_str().unwrap()] {
        assert!(e.b.saves_import(bad).is_err(), "{bad}");
    }
}

#[test]
fn saves_are_exported_outside_the_apps_own_files() {
    let e = Env::new();
    let out = e.scratch.path().join("documents");
    std::fs::create_dir_all(&out).unwrap();
    assert!(e.b.saves_export(out.to_str().unwrap()).is_err(), "nothing to export yet");
    let dir = saves_folder(&e);
    e.b.saves_protect(dir.to_str().unwrap()).unwrap();
    assert!(e.b.saves_export(dir.to_str().unwrap()).is_err(), "not into the save folder");
    let made = std::path::PathBuf::from(e.b.saves_export(out.to_str().unwrap()).unwrap());
    assert_eq!(std::fs::read(made.join("current/slot1/save.dat")).unwrap(), b"first");
    assert_eq!(std::fs::read_dir(made.join("copies")).unwrap().count(), 1);
}

#[test]
fn an_export_brought_back_holds_the_saves_that_were_current() {
    let e = Env::new();
    let out = e.scratch.path().join("documents");
    std::fs::create_dir_all(&out).unwrap();
    let dir = saves_folder(&e);
    e.b.saves_protect(dir.to_str().unwrap()).unwrap();
    let made = e.b.saves_export(out.to_str().unwrap()).unwrap();
    std::fs::write(dir.join("slot1/save.dat"), b"later").unwrap();
    let s = e.b.saves_import(&made).unwrap();
    e.b.snapshot_restore(&s.snapshots[0].id).unwrap();
    assert_eq!(std::fs::read(dir.join("slot1/save.dat")).unwrap(), b"first");
    std::fs::remove_dir_all(std::path::Path::new(&made).join("current")).unwrap();
    assert!(e.b.saves_import(&made).is_err(), "only older copies: the person picks one");
}

#[test]
fn a_save_folder_a_port_brings_is_copied_at_once_and_a_lone_account_folder_in_a_zip_stays() {
    let e = Env::new();
    let dir = saves_folder(&e);
    let zip = e.scratch.path().join("backup.zip");
    let mut w = zip::ZipWriter::new(std::fs::File::create(&zip).unwrap());
    w.start_file("76561190000000000/a.sav", zip::write::SimpleFileOptions::default()).unwrap();
    std::io::Write::write_all(&mut w, b"zipped").unwrap();
    w.finish().unwrap();
    // no folder chosen yet: a name that is not obviously a wrapper is kept
    let brought = e.b.saves_import(zip.to_str().unwrap()).unwrap().snapshots.len();
    assert_eq!(brought, 1);
    e.b.saves_adopt(&dir);
    let s = e.b.saves_get().unwrap();
    assert_eq!(s.snapshots.len(), 2, "copied as soon as it became the save folder");
    let id = s.snapshots.iter().find(|c| c.label == "Brought in by you").unwrap().id.clone();
    e.b.snapshot_restore(&id).unwrap();
    assert_eq!(std::fs::read(dir.join("76561190000000000/a.sav")).unwrap(), b"zipped");
}

#[test]
fn an_account_folder_stays_in_a_zip_and_a_folder_empty_when_adopted_keeps_its_first_progress() {
    let e = Env::new();
    let dir = e.scratch.path().join("fresh-port-saves");
    std::fs::create_dir_all(&dir).unwrap();
    e.b.saves_adopt(&dir);
    assert!(e.b.saves_get().unwrap().snapshots.is_empty());
    e.b.saves_set(dir.to_str().unwrap(), 1).unwrap();
    e.b.snapshot_before_launch();
    assert!(e.b.saves_get().unwrap().snapshots.is_empty(), "nothing to copy, and nothing used up");
    std::fs::write(dir.join("save.dat"), b"one").unwrap();
    e.b.snapshot_before_launch();
    let first = e.b.saves_get().unwrap().snapshots[0].id.clone();
    for n in 0..3 {
        std::fs::write(dir.join("save.dat"), vec![b'x'; 10 + n]).unwrap();
        e.b.snapshot_before_launch();
    }
    assert!(e.b.saves_get().unwrap().snapshots.iter().any(|c| c.id == first));
    let zip = e.scratch.path().join("steam.zip");
    let mut w = zip::ZipWriter::new(std::fs::File::create(&zip).unwrap());
    w.start_file("76561190000000000/a.sav", zip::write::SimpleFileOptions::default()).unwrap();
    std::io::Write::write_all(&mut w, b"zipped").unwrap();
    w.finish().unwrap();
    let s = e.b.saves_import(zip.to_str().unwrap()).unwrap();
    e.b.snapshot_restore(&s.snapshots[0].id).unwrap();
    assert!(dir.join("76561190000000000/a.sav").is_file());
}

#[test]
fn a_new_download_drops_old_versions_but_the_last_one_pinned_ones_and_files() {
    let e = Env::new();
    let add = |rev: &str, source| {
        e.b.vault().upsert_installed(&hz_vault::InstalledMod { ident: "ann/one".into(), rev: rev.into(), source, size: 1, installed_at: 1 }).unwrap();
    };
    for rev in ["1.0.0", "1.0.5", "1.1.0", "1.2.0", "2.0.0"] {
        add(rev, hz_vault::Source::Platform);
    }
    add("0.9.0", hz_vault::Source::Local);
    let game = e.b.game_row_id().unwrap();
    let lo = e.b.vault().create_loadout(game, "Old one").unwrap();
    e.b.vault().set_entries(lo.id, &[hz_vault::Entry { ident: "ann/one".into(), enabled: true, pinned_rev: Some("1.0.0".into()), tunables: serde_json::json!({}) }]).unwrap();
    // a pin in another game folder's loadout counts too
    let other = e.b.vault().add_game("/elsewhere", "manual", None).unwrap().id;
    let other = e.b.vault().create_loadout(other, "Other").unwrap();
    e.b.vault().set_entries(other.id, &[hz_vault::Entry { ident: "ann/one".into(), enabled: true, pinned_rev: Some("1.0.5".into()), tunables: serde_json::json!({}) }]).unwrap();
    e.b.prune_old_revs("ann/one", "2.0.0").unwrap();
    let mut left: Vec<String> = e.b.vault().installed().unwrap().into_iter().map(|m| m.rev).collect();
    left.sort();
    assert_eq!(left, ["0.9.0", "1.0.0", "1.0.5", "1.2.0", "2.0.0"]);
}
