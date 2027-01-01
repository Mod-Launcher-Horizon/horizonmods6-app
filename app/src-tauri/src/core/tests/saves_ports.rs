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

/// A virus scanner, a backup or a sync program has a save open at the moment a copy is put back.
#[cfg(windows)]
#[test]
fn a_copy_is_put_back_although_another_program_has_a_save_open_for_a_moment() {
    use std::os::windows::fs::OpenOptionsExt;
    let e = Env::new();
    let dir = saves_folder(&e);
    let file = dir.join("slot1/save.dat");
    e.b.saves_set(dir.to_str().unwrap(), 5).unwrap();
    std::fs::write(&file, b"good").unwrap();
    let id = e.b.snapshot_now().unwrap().snapshots[0].id.clone();
    std::fs::write(&file, b"bad").unwrap();
    let open = || std::fs::File::options().read(true).share_mode(3).open(&file).unwrap();

    let held = open();
    let said = e.b.snapshot_restore(&id).unwrap_err().message;
    assert!(said.starts_with("Nothing was changed. The folder could not be moved: ") && said.contains("(error "), "{said}");
    assert_eq!(std::fs::read(&file).unwrap(), b"bad");
    let scanner = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(700));
        drop(held);
    });
    e.b.snapshot_restore(&id).unwrap();
    scanner.join().unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"good");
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
