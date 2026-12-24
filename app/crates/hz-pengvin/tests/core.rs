//! The whole program against a stand-in for PengVIn: a shell script that prints what PengVIn prints.
#![cfg(target_os = "linux")]
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::{Mutex, MutexGuard};

/// The tests write programs and start them. A program that another thread starts in between would hold the one being written
/// open, and Linux refuses to start a file that is open for writing; so one test runs at a time.
static ONE: Mutex<()> = Mutex::new(());

struct Setup {
    dir: tempfile::TempDir,
    _one: MutexGuard<'static, ()>,
}

impl Setup {
    /// `script` runs in place of PengVIn; None leaves PengVIn uninstalled.
    fn new(script: Option<&str>) -> Self {
        let s = Self { _one: ONE.lock().unwrap_or_else(|e| e.into_inner()), dir: tempfile::tempdir().unwrap() };
        std::fs::create_dir_all(s.path("game folder")).unwrap();
        if let Some(script) = script {
            let bin = s.path("data/PengVIn/current");
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::write(bin.join("pengvin"), format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n{script}\n", s.path("args").display())).unwrap();
            std::fs::set_permissions(bin.join("pengvin"), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        // a copy, as HorizonMods keeps one: the mods go beside the program
        std::fs::copy(env!("CARGO_BIN_EXE_pengvin-core"), s.path("pengvin-core")).unwrap();
        s.request(json!([]));
        s
    }

    fn request(&self, plugins: Value) {
        let game = self.path("game folder");
        let request = json!({ "api": 1, "game": { "dir": game, "exe": game.join("game_scarlett_master.exe") }, "plugins": plugins, "events": self.path("events") });
        std::fs::write(self.path("request.json"), request.to_string()).unwrap();
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.dir.path().join(rel)
    }

    fn call(&self, args: &[&str]) -> Output {
        Command::new(self.path("pengvin-core")).args(args).env("XDG_DATA_HOME", self.path("data")).env("HORIZON_CORE_REQUEST", self.path("request.json")).output().unwrap()
    }

    fn check(&self) -> Value {
        let out = self.call(&["horizon-core", "check"]);
        assert!(out.status.success());
        serde_json::from_slice(out.stdout.trim_ascii_end().rsplit(|b| *b == b'\n').next().unwrap()).unwrap()
    }

    fn events(&self) -> Vec<Value> {
        std::fs::read_to_string(self.path("events")).unwrap_or_default().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    fn args(&self) -> Vec<String> {
        std::fs::read_to_string(self.path("args")).unwrap().lines().map(str::to_owned).collect()
    }
}

#[test]
fn a_check_passes_pengvins_problems_on_and_reports_nothing() {
    let s = Setup::new(Some(r#"echo '{"command":"x","problems":[]}'"#));
    assert_eq!(s.check(), json!({ "api": 1, "ok": true, "problems": [] }));
    assert_eq!(s.args(), ["run", "--json", "--game", s.path("game folder").to_str().unwrap(), "--dry-run"]);

    drop(s);
    let s = Setup::new(Some(r#"echo '{"problems":[{"code":13,"kind":"game","message":"no game here"}]}'; exit 13"#));
    assert_eq!(s.check(), json!({ "api": 1, "ok": false, "problems": ["no game here"] }));
    assert!(s.events().is_empty());
}

#[test]
fn a_check_without_pengvin_or_without_an_answer_says_no() {
    let s = Setup::new(None);
    assert!(s.check()["problems"][0].as_str().unwrap().starts_with("PengVIn is not installed"));
    drop(s);
    let s = Setup::new(Some("echo 'something else'"));
    assert_eq!(s.check()["ok"], false);
}

#[test]
fn a_run_reports_the_start_once_and_ends_with_the_games_exit_code() {
    let title = r#"echo '{"event":"phase","phase":"title","state":"started","code":null}'"#;
    let s = Setup::new(Some(&format!("echo '{{\"event\":\"started\",\"run\":\"r\",\"profile\":null,\"log\":\"/l\"}}'\necho 'not json'\n{title}\n{title}\nexit 7")));
    assert_eq!(s.call(&["horizon-core", "run"]).status.code(), Some(7));
    assert_eq!(s.events(), [json!({ "event": "started", "game": s.path("game folder/game_scarlett_master.exe") })]);
    let mods = format!("title.mods={}", s.path("mods").display());
    assert_eq!(s.args(), ["run", "--json", "--game", s.path("game folder").to_str().unwrap(), "--set", &mods]);
}

#[test]
fn the_plugins_are_there_and_on_when_pengvin_starts_and_each_is_reported() {
    let s = Setup::new(None);
    let script = format!(
        r#"cd '{}' && cat speed.so .pengvin/state.toml > ../seen
echo '{{"event":"shaders","done":1,"total":4,"compiled":1,"cached":0,"failed":0,"seconds":1}}'
echo '{{"event":"shaders","done":1,"total":4,"compiled":1,"cached":0,"failed":0,"seconds":2}}'
echo '{{"event":"phase","phase":"title","state":"started","code":null}}'
printf 'loaded\t1\tspeed.so\n' > .part && mv .part .last-load
i=0; until grep -q '"plugin"' '{}' || [ $i -gt 50 ]; do sleep 0.1; i=$((i+1)); done; cp '{}' ../while-it-ran"#,
        s.path("mods").display(),
        s.path("events").display(),
        s.path("events").display()
    );
    let bin = s.path("data/PengVIn/current");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("pengvin"), format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(bin.join("pengvin"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let file = s.path("game folder/horizon/plugins/speed.so");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "library\n").unwrap();
    s.request(json!([{ "mod": "bob/speed", "file": file }, { "mod": "ann/old", "file": "/g/old.asi" }]));

    assert_eq!(s.call(&["horizon-core", "run"]).status.code(), Some(0));
    assert_eq!(std::fs::read_to_string(s.path("seen")).unwrap(), "library\n[enabled]\n\"speed\" = true\n");
    assert!(std::fs::read_to_string(s.path("while-it-ran")).unwrap().contains("bob/speed"), "told while the game runs");
    let events = s.events();
    assert_eq!(events.iter().map(|e| e["event"].as_str().unwrap()).collect::<Vec<_>>(), ["status", "started", "plugin", "plugin"]);
    assert!(events[0]["message"].as_str().unwrap().contains("25%"));
    assert_eq!(events[2], json!({ "event": "plugin", "mod": "bob/speed", "ok": true }));
    assert!(events[3]["ok"] == false && events[3]["error"].as_str().unwrap().contains("Windows"));
}

#[test]
fn a_check_names_the_saves_and_says_when_the_game_is_open_already() {
    let s = Setup::new(Some(r#"echo '{"problems":[],"config":{"entries":[{"key":"paths.saves","source":"default","value":"/my saves"}]}}'"#));
    assert_eq!(s.check(), json!({ "api": 1, "ok": true, "problems": [], "saves": "/my saves" }));
    // the game of this PengVIn: a program below its folder, called with `title`
    let build = s.path("data/PengVIn/versions/one");
    std::fs::create_dir_all(&build).unwrap();
    std::fs::copy("/bin/sh", build.join("pengvin")).unwrap();
    std::fs::write(build.join("title"), "read forever").unwrap();
    let mut game = Command::new(build.join("pengvin")).arg("title").current_dir(&build).stdin(Stdio::piped()).spawn().unwrap();
    let answer = s.check();
    game.kill().unwrap();
    game.wait().unwrap();
    assert!(answer["ok"] == false && answer["problems"][0].as_str().unwrap().contains("already running"), "{answer}");
}

#[test]
fn an_appimages_own_paths_do_not_reach_pengvin() {
    let s = Setup::new(None);
    let bin = s.path("data/PengVIn/current");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("pengvin"), "#!/bin/sh\necho \"{\\\"message\\\":\\\"$LD_LIBRARY_PATH|$GTK_PATH|$APPDIR\\\"}\"\n").unwrap();
    std::fs::set_permissions(bin.join("pengvin"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let out = Command::new(s.path("pengvin-core")).args(["horizon-core", "check"]).env("XDG_DATA_HOME", s.path("data")).env("HORIZON_CORE_REQUEST", s.path("request.json")).envs([("APPDIR", "/tmp/.mount_x"), ("LD_LIBRARY_PATH", "/tmp/.mount_x/usr/lib:/opt/mine"), ("GTK_PATH", "/tmp/.mount_x/gtk")]).output().unwrap();
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(answer["problems"], json!(["/opt/mine||"]));
}

#[test]
fn a_run_that_never_reaches_the_game_says_why() {
    let s = Setup::new(Some(r#"echo '{"event":"refused","kind":"locked","code":14,"message":"another run is on"}'; exit 14"#));
    assert_eq!(s.call(&["horizon-core", "run"]).status.code(), Some(1));
    assert_eq!(s.events(), [json!({ "event": "error", "message": "another run is on" })]);

    drop(s);
    let s = Setup::new(Some(r#"echo '{"event":"started","run":"r","profile":null,"log":"/runs/r.log"}'; exit 130"#));
    s.call(&["horizon-core", "run"]);
    assert!(s.events()[0]["message"].as_str().unwrap().ends_with("Its log is /runs/r.log."));
}

#[test]
fn anything_but_the_two_calls_is_refused_and_starts_nothing() {
    let s = Setup::new(Some("exit 0"));
    for args in [&[][..], &["horizon-core"], &["horizon-core", "dance"], &["run"]] {
        assert_eq!(s.call(args).status.code(), Some(2));
    }
    assert!(!s.path("args").exists());
}
