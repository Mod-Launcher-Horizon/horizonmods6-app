//! Save copies the player made, and what adding a port takes the place of.
use super::super::port_store::InstalledPort;
use super::*;
use std::path::Path;

fn notices(e: &Env, kind: &str) -> Vec<String> {
    e.b.vault().notices(true).unwrap().into_iter().filter(|n| n.kind == kind).map(|n| n.body).collect()
}

#[test]
fn launches_never_delete_a_copy_the_player_made() {
    let e = Env::new();
    let dir = saves_folder(&e);
    let save = |text: &str| std::fs::write(dir.join("profile.cfg"), text).unwrap();
    e.b.saves_set(dir.to_str().unwrap(), 2).unwrap();
    save("good");
    let mine = e.b.snapshot_now().unwrap().snapshots[0].id.clone();
    for i in 1..=4 {
        save(&format!("damaged{}", "!".repeat(i)));
        e.b.snapshot_before_launch();
    }
    let left = e.b.saves_get().unwrap().snapshots;
    assert_eq!(left.len(), 3, "two automatic ones, and the player's");
    assert_eq!(left.last().unwrap().id, mine);
    e.b.snapshot_restore(&mine).unwrap();
    assert_eq!(std::fs::read(dir.join("profile.cfg")).unwrap(), b"good");
    assert!(!e.b.snapshot_delete(&mine).unwrap().snapshots.iter().any(|s| s.id == mine), "the player can");
}

fn port(home: &Path, id: &str, own: bool, folder: String) -> InstalledPort {
    std::fs::create_dir_all(home).unwrap();
    let exe = home.join(format!("{id}.exe"));
    std::fs::write(&exe, b"x").unwrap();
    InstalledPort { id: id.into(), name: id.into(), url: String::new(), exe: exe.display().to_string(), args: String::new(), standalone: true, folder, home: home.display().to_string(), own_folder: own }
}

/// A folder with a save of its own, added while the shared saves already hold an older one.
fn swapped(e: &Env) -> PathBuf {
    std::fs::create_dir_all(e.root.join("gamedata/saves")).unwrap();
    std::fs::write(e.root.join("gamedata/saves/slot1.sav"), b"shared, older").unwrap();
    let mine = e.scratch.path().join("mine");
    std::fs::create_dir_all(mine.join("data")).unwrap();
    std::fs::write(mine.join("data/slot1.sav"), b"my own, newer").unwrap();
    e.b.register_port(port(&mine, "larp", true, String::new())).unwrap();
    assert_eq!(std::fs::read(mine.join("data/slot1.sav")).unwrap(), b"shared, older");
    mine
}

#[test]
fn saves_set_aside_for_the_shared_ones_are_named_and_can_come_back() {
    let e = Env::new();
    let mine = swapped(&e);
    let aside = PathBuf::from(e.b.ports_installed()[0].own_saves.clone().unwrap());
    assert_eq!(std::fs::read(aside.join("slot1.sav")).unwrap(), b"my own, newer");
    let told = notices(&e, "saves");
    assert!(told.len() == 1 && told[0].contains(&aside.display().to_string()), "{told:?}");
    e.b.ports_activate("larp").unwrap();
    assert_eq!(notices(&e, "saves").len(), 1, "said once");

    e.b.ports_uninstall_with("larp", false, true).unwrap();
    assert_eq!(std::fs::read(mine.join("data/slot1.sav")).unwrap(), b"my own, newer");
    assert!(!aside.exists());
    let beside = std::fs::read_dir(&mine).unwrap().flatten().find(|d| d.file_name().to_string_lossy().starts_with("data.hz-shared-")).unwrap();
    assert_eq!(std::fs::read(beside.path().join("slot1.sav")).unwrap(), b"shared, older");
    assert_eq!(std::fs::read(e.root.join("gamedata/saves/slot1.sav")).unwrap(), b"shared, older");
}

#[test]
fn unasked_the_shared_saves_stay_in_the_folder_and_the_old_ones_beside_them() {
    let e = Env::new();
    let mine = swapped(&e);
    let aside = PathBuf::from(e.b.ports_installed()[0].own_saves.clone().unwrap());
    e.b.ports_uninstall("larp", false).unwrap();
    assert_eq!(std::fs::read(mine.join("data/slot1.sav")).unwrap(), b"shared, older");
    assert_eq!(std::fs::read(aside.join("slot1.sav")).unwrap(), b"my own, newer");
}

#[test]
fn saves_inside_a_port_that_is_deleted_are_moved_out_first() {
    let e = Env::new();
    std::fs::create_dir_all(e.root.join("gamedata/saves")).unwrap();
    std::fs::write(e.root.join("gamedata/saves/slot1.sav"), b"shared").unwrap();
    let home = e.root.join("ports/sample/current");
    std::fs::create_dir_all(home.join("data")).unwrap();
    std::fs::write(home.join("data/slot1.sav"), b"came with it").unwrap();
    e.b.register_port(port(&home, "sample", false, e.root.join("ports/sample").display().to_string())).unwrap();
    e.b.ports_uninstall("sample", false).unwrap();
    assert!(!home.exists());
    let kept = std::fs::read_dir(e.root.join("gamedata")).unwrap().flatten().find(|d| d.file_name().to_string_lossy().starts_with("saves-sample-")).unwrap();
    assert_eq!(std::fs::read(kept.path().join("slot1.sav")).unwrap(), b"came with it");
}

/// A port that a script starts, in a folder the person chose: on a drive that is not connected now, or moved.
#[test]
fn a_port_whose_folder_is_gone_is_named_when_it_is_chosen() {
    let e = Env::new();
    let home = e.scratch.path().join("usb").join("larp");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("launch.cmd"), b"rem go").unwrap();
    let shell = e.scratch.path().join("cmd.exe");
    std::fs::write(&shell, b"x").unwrap();
    let larp = InstalledPort { exe: shell.display().to_string(), args: format!("/c \"{}\"", home.join("launch.cmd").display()), ..port(&home, "larp", true, String::new()) };
    e.b.register_port(larp).unwrap();
    let other = e.scratch.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    e.b.register_port(port(&other, "other", true, String::new())).unwrap();
    std::fs::rename(e.scratch.path().join("usb"), e.scratch.path().join("away")).unwrap();
    let why = e.b.ports_activate("larp").unwrap_err().message;
    assert!(why.contains("launch.cmd was not found") && why.contains("connect it"), "{why}");
    std::fs::rename(e.scratch.path().join("away"), e.scratch.path().join("usb")).unwrap();
    e.b.ports_activate("larp").unwrap();
}

#[test]
fn the_players_own_launcher_comes_back_when_the_port_goes() {
    let e = Env::new();
    let own = e.scratch.path().join("own-launcher.exe");
    std::fs::write(&own, b"x").unwrap();
    e.b.launcher_set(own.to_str().unwrap(), "--own", false).unwrap();
    let before = e.b.launcher_get();
    e.b.register_port(port(&e.scratch.path().join("one"), "one", true, String::new())).unwrap();
    e.b.register_port(port(&e.scratch.path().join("two"), "two", true, String::new())).unwrap();
    assert!(e.b.launcher_get().exe.ends_with("two.exe"));
    e.b.ports_uninstall("one", false).unwrap();
    assert!(e.b.launcher_get().exe.ends_with("two.exe"), "a port that is not in use changes nothing");
    e.b.ports_uninstall("two", false).unwrap();
    assert_eq!(e.b.launcher_get(), before);

    // a launcher the player took out themselves does not come back
    e.b.launcher_set("", "", false).unwrap();
    e.b.register_port(port(&e.scratch.path().join("one"), "one", true, String::new())).unwrap();
    e.b.ports_uninstall("one", false).unwrap();
    assert!(e.b.launcher_get().exe.is_empty());
}
