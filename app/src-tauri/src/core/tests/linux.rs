//! What differs on Linux: links, letter case, programs that are not .exe files, and starting a Windows game through wine.
use super::*;
use std::os::unix::fs::{PermissionsExt, symlink};

fn program(e: &Env, name: &str) -> PathBuf {
    let p = e.scratch.path().join(name);
    std::fs::write(&p, b"#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

#[test]
fn a_game_picked_through_a_link_is_the_same_game() {
    let e = Env::new();
    let link = e.scratch.path().join("link");
    symlink(&e.game, &link).unwrap();
    let before = e.b.game_status();
    let after = e.b.add_game_folder(link.to_str().unwrap()).unwrap();
    assert_eq!((after.installs.len(), after.active_id), (before.installs.len(), before.active_id));
}

#[test]
fn links_in_a_save_folder_survive_a_copy_and_a_restore() {
    let e = Env::new();
    let (real, link, out) = (e.scratch.path().join("saves"), e.scratch.path().join("to-saves"), e.scratch.path().join("elsewhere"));
    std::fs::create_dir_all(&real).unwrap();
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(real.join("slot1"), b"1").unwrap();
    symlink("slot1", real.join("latest")).unwrap();
    symlink(&out, real.join("profile")).unwrap();
    symlink(&real, &link).unwrap();
    let s = e.b.saves_set(link.to_str().unwrap(), 5).unwrap();
    assert_eq!(PathBuf::from(&s.dir), real.canonicalize().unwrap(), "a link to the folder stands for the folder");
    let s = e.b.snapshot_now().unwrap();
    std::fs::write(real.join("slot1"), b"2").unwrap();
    e.b.snapshot_restore(&s.snapshots[0].id).unwrap();
    assert_eq!(std::fs::read(real.join("latest")).unwrap(), b"1");
    assert_eq!(std::fs::read_link(real.join("profile")).unwrap(), out);
    // a link does not get around the check for our own folder
    let own = e.scratch.path().join("own");
    symlink(&e.b.dirs.root, &own).unwrap();
    assert!(e.b.saves_set(own.to_str().unwrap(), 5).unwrap_err().message.contains("own files"));
}

#[test]
fn a_mod_replaces_the_games_file_whatever_its_case_and_reset_brings_it_back() {
    let e = Env::new();
    std::fs::create_dir_all(e.game.join("Horizon/Data")).unwrap();
    std::fs::write(e.game.join("Horizon/Data/Car.cfg"), b"original").unwrap();
    let before = e.snapshot();
    e.mod_on("ann/car", "1.0.0", "data/car.cfg");
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    assert_eq!(std::fs::read(e.game.join("Horizon/Data/Car.cfg")).unwrap(), b"ann/car");
    assert!(!e.game.join("horizon").exists());
    e.b.launch(LaunchMode::Stock).unwrap();
    wait_idle(&e.b);
    assert_eq!(e.snapshot(), before);
}

#[test]
fn a_launcher_needs_no_exe_name_but_must_be_allowed_to_run() {
    let e = Env::new();
    let wine = program(&e, "wine");
    e.b.launcher_set(wine.to_str().unwrap(), "", false).unwrap();
    std::fs::set_permissions(&wine, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(e.b.launcher_set(wine.to_str().unwrap(), "", false).unwrap_err().message.contains("allowed to run"));
    assert!(!e.b.launcher_set("/nowhere", "", false).unwrap_err().message.contains(".exe"));
}

#[test]
fn a_windows_mod_loader_and_the_game_go_through_wine() {
    let e = Env::new();
    let loader = PackFolder::new("ann/loader", "1.0.0").file("load.exe", b"MZ").place("load.exe", Some("game:/horizon/load.exe")).loader("load.exe", &["--go"]);
    e.b.library_install_from_file(e.pack(loader, "loader.hzpack").to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/loader", true).unwrap();
    let wine = program(&e, "wine");
    e.b.launcher_set(wine.to_str().unwrap(), "--quiet", false).unwrap();
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    assert_eq!(*lock(&e.spawner.started), [wine]);
    let game = e.b.game_status().installs[0].path.clone();
    let args = lock(&e.spawner.args)[0].clone();
    assert_eq!(args[..3], ["--quiet".to_owned(), format!("{game}/horizon/load.exe"), "--go".to_owned()]);
    assert!(args[3].starts_with(&game) && args.len() == 4, "the game comes last: {args:?}");
}

#[test]
fn the_reason_a_windows_game_does_not_start_reaches_the_person() {
    use crate::core::{Spawner, StdSpawner};
    let game = hz_locate::LaunchPlan::standalone("/g/Game.exe".into(), vec![]);
    let e = StdSpawner.spawn(&game).err().unwrap();
    assert!(crate::core::apply::spawn_error(&e).contains("Set a Launcher in Settings"));
    assert!(crate::core::apply::spawn_error(&std::io::Error::from_raw_os_error(39)).contains("not empty"));
}

#[test]
fn windows_plugins_that_cannot_load_are_named() {
    let e = Env::new();
    let plug = PackFolder::new("ann/plug", "1.0.0").file("p.dll", b"MZ").place("p.dll", Some("game:/horizon/plugins/p.dll")).plugin("p.dll");
    e.b.library_install_from_file(e.pack(plug, "plug.hzpack").to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/plug", true).unwrap();
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    assert!(e.b.notices_unread().unwrap().iter().any(|n| n.body.contains("will not load")));
}
