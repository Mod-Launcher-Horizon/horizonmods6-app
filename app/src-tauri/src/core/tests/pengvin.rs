//! The game run through PengVIn: the port, its core and the mods for it.
use super::*;

/// PengVIn as its own installer leaves it, below a data folder.
fn pengvin(e: &Env) -> PathBuf {
    let data = e.scratch.path().join("xdg");
    std::fs::create_dir_all(data.join("PengVIn/current")).unwrap();
    std::fs::write(data.join("PengVIn/current/pengvin"), b"#!/bin/sh\n").unwrap();
    std::fs::set_permissions(data.join("PengVIn/current/pengvin"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    data
}

fn plugin(e: &Env, ident: &str, file: &str) {
    let name = ident.replace('/', "-");
    let p = PackFolder::new(ident, "1.0.0").file(file, b"lib").place(file, Some(&format!("game:/horizon/plugins/{name}/{file}"))).plugin(file);
    e.b.library_install_from_file(e.pack(p, &format!("{name}.hzpack")).to_str().unwrap()).unwrap();
    e.b.library_set_enabled(ident, true).unwrap();
}

fn told(e: &Env) -> String {
    e.b.notices_unread().unwrap().into_iter().map(|n| n.body).collect()
}

const STARTED: &str = "{\"event\":\"started\",\"game\":\"/g\"}\n";

#[test]
fn a_pengvin_that_is_there_is_used_and_the_core_this_app_carries_really_runs() {
    let e = Env::new();
    assert!(e.b.pengvin_use_installed_in(e.scratch.path()).is_err(), "there is none");
    let done = e.b.pengvin_use_installed_in(&pengvin(&e)).unwrap();
    // "text file busy" while another test starts a program at the moment this one was written
    let out = (0..100).find_map(|_| std::process::Command::new(&done.launcher.exe).output().map_err(|_| std::thread::sleep(std::time::Duration::from_millis(20))).ok()).unwrap();
    assert!(out.status.code() == Some(2) && String::from_utf8_lossy(&out.stderr).contains("HorizonMods starts this program"));
    *lock(&e.procs.0) = vec!["pengvin-core".into()];
    assert!(e.b.is_game_running());
    lock(&e.procs.0).clear();
    // taking the port off leaves PengVIn, which is the person's
    let id = e.b.ports_installed()[0].id.clone();
    assert!(e.b.ports_installed()[0].keeps_files);
    e.b.ports_uninstall(&id, true).unwrap();
    assert!(e.scratch.path().join("xdg/PengVIn/current/pengvin").is_file() && e.b.launcher_get().exe.is_empty());
}

#[test]
fn a_launch_gives_it_the_linux_plugins_names_the_other_mods_and_copies_its_saves() {
    let e = Env::new();
    e.b.pengvin_use_installed_in(&pengvin(&e)).unwrap();
    plugin(&e, "ann/linux", "libann.so");
    plugin(&e, "bob/windows", "bob.dll");
    let saves = e.scratch.path().join("pengvin-saves");
    std::fs::create_dir_all(&saves).unwrap();
    std::fs::write(saves.join("slot"), b"chapter 3").unwrap();
    *lock(&e.spawner.core) = (json!({ "api": 1, "ok": true, "problems": [], "saves": saves }).to_string(), STARTED.into());
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    let request = lock(&e.spawner.requests).last().cloned().unwrap();
    let file = e.game.join("horizon/plugins/ann-linux/libann.so");
    assert_eq!(request["plugins"], json!([{ "mod": "ann/linux", "file": file }]));
    assert!(file.is_file());
    let told = told(&e);
    assert!(told.contains(".so") && told.contains("bob/windows") && !told.contains("ann/linux"), "{told}");
    let copies = e.b.saves_get().unwrap();
    assert_eq!((copies.dir.as_str(), copies.snapshots.len()), (saves.to_str().unwrap(), 1));
    // switched off by the person, it stays off
    e.b.saves_set("", 5).unwrap();
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    assert!(e.b.saves_get().unwrap().dir.is_empty());
}

#[test]
fn its_progress_is_shown_and_a_crash_after_the_start_is_the_games() {
    let e = Env::new();
    e.b.pengvin_use_installed_in(&pengvin(&e)).unwrap();
    let ok = r#"{"api":1,"ok":true,"problems":[]}"#;
    *lock(&e.spawner.plays) = Some((e.procs.clone(), "pengvin-core".into()));
    *lock(&e.spawner.core) = (ok.into(), "{\"event\":\"status\",\"message\":\"Shaders: 40%\"}\n".into());
    e.b.launch(LaunchMode::Stock).unwrap();
    wait_until("the progress", || e.b.launch_state().message == "Shaders: 40%");
    std::fs::write(lock(&e.spawner.requests)[0]["events"].as_str().unwrap(), STARTED).unwrap();
    wait_until("the start", || e.b.launch_state().message == "Game is running.");
    let mods = "{\"event\":\"plugin\",\"mod\":\"a/b\",\"ok\":true}\n{\"event\":\"plugin\",\"mod\":\"a/c\",\"ok\":false,\"error\":\"Bad file.\"}\n";
    std::fs::write(lock(&e.spawner.requests)[0]["events"].as_str().unwrap(), format!("{STARTED}{mods}")).unwrap();
    wait_until("the mods", || e.b.launch_state().message == "Game is running. PengVIn loaded 1 of 2 mods. a/c did not load: Bad file.");
    wait_idle(&e.b);

    *lock(&e.spawner.core) = (ok.into(), STARTED.into());
    *lock(&e.spawner.crash_when_exists) = Some("pengvin-core".into());
    e.b.launch(LaunchMode::Stock).unwrap();
    wait_idle(&e.b);
    let state = e.b.launch_state();
    assert!(state.phase == LaunchPhase::Failed && state.message.contains("stopped with an error"), "{}", state.message);
}

#[test]
fn a_pengvin_added_before_there_was_a_core_is_moved_over_and_an_old_core_is_renewed() {
    let e = Env::new();
    let exe = pengvin(&e).join("PengVIn/current/pengvin").display().to_string();
    let old = super::super::port_store::InstalledPort { id: "pengvin".into(), name: "PengVIn".into(), url: String::new(), exe, args: "gui".into(), standalone: true, folder: String::new(), home: String::new(), own_folder: false };
    e.b.register_port(old).unwrap();
    *lock(&e.spawner.core) = (r#"{"api":1,"ok":true}"#.into(), STARTED.into());
    e.b.launch(LaunchMode::Stock).unwrap();
    wait_idle(&e.b);
    let core = PathBuf::from(e.b.launcher_get().exe);
    assert!(core.ends_with("cores/pengvin/pengvin-core") && e.b.ports_installed().len() == 1);
    std::fs::write(&core, b"an older one").unwrap();
    e.b.launch(LaunchMode::Stock).unwrap();
    wait_idle(&e.b);
    assert!(std::fs::metadata(&core).unwrap().len() > 100_000);
}
