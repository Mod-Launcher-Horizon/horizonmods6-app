//! The whole program against a stand-in for PengVIn: a shell script that prints what PengVIn prints.
#![cfg(target_os = "linux")]
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};

struct Setup {
    dir: tempfile::TempDir,
}

impl Setup {
    /// `script` runs in place of PengVIn; None leaves PengVIn uninstalled.
    fn new(script: Option<&str>) -> Self {
        let s = Self { dir: tempfile::tempdir().unwrap() };
        std::fs::create_dir_all(s.path("game folder")).unwrap();
        if let Some(script) = script {
            let bin = s.path("data/PengVIn/current");
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::write(bin.join("pengvin"), format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n{script}\n", s.path("args").display())).unwrap();
            std::fs::set_permissions(bin.join("pengvin"), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let game = s.path("game folder");
        let request = json!({ "api": 1, "game": { "dir": game, "exe": game.join("game_scarlett_master.exe") }, "plugins": [], "events": s.path("events") });
        std::fs::write(s.path("request.json"), request.to_string()).unwrap();
        s
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.dir.path().join(rel)
    }

    fn call(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_pengvin-core")).args(args).env("XDG_DATA_HOME", self.path("data")).env("HORIZON_CORE_REQUEST", self.path("request.json")).output().unwrap()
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

    let s = Setup::new(Some(r#"echo '{"problems":[{"code":13,"kind":"game","message":"no game here"}]}'; exit 13"#));
    assert_eq!(s.check(), json!({ "api": 1, "ok": false, "problems": ["no game here"] }));
    assert!(s.events().is_empty());
}

#[test]
fn a_check_without_pengvin_or_without_an_answer_says_no() {
    let s = Setup::new(None);
    assert!(s.check()["problems"][0].as_str().unwrap().starts_with("PengVIn is not installed"));
    let s = Setup::new(Some("echo 'something else'"));
    assert_eq!(s.check()["ok"], false);
}

#[test]
fn a_run_reports_the_start_once_and_ends_with_the_games_exit_code() {
    let title = r#"echo '{"event":"phase","phase":"title","state":"started","code":null}'"#;
    let s = Setup::new(Some(&format!("echo '{{\"event\":\"started\",\"run\":\"r\",\"profile\":null,\"log\":\"/l\"}}'\necho 'not json'\n{title}\n{title}\nexit 7")));
    assert_eq!(s.call(&["horizon-core", "run"]).status.code(), Some(7));
    assert_eq!(s.events(), [json!({ "event": "started", "game": s.path("game folder/game_scarlett_master.exe") })]);
    assert_eq!(s.args(), ["run", "--json", "--game", s.path("game folder").to_str().unwrap()]);
}

#[test]
fn a_run_that_never_reaches_the_game_says_why() {
    let s = Setup::new(Some(r#"echo '{"event":"refused","kind":"locked","code":14,"message":"another run is on"}'; exit 14"#));
    assert_eq!(s.call(&["horizon-core", "run"]).status.code(), Some(1));
    assert_eq!(s.events(), [json!({ "event": "error", "message": "another run is on" })]);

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
