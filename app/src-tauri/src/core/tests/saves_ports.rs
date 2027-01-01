//! Save copies the player made, and what adding a port takes the place of.
use super::super::port_store::InstalledPort;
use super::*;
use std::path::Path;

fn notices(e: &Env, kind: &str) -> Vec<String> {
    e.b.vault().notices(true).unwrap().into_iter().filter(|n| n.kind == kind).map(|n| n.body).collect()
}

/// The game saves, or the store's cloud brings saves, while they are copied: the copy is of one moment, and there is no error.
#[test]
fn saves_that_change_while_they_are_copied_are_copied_again() {
    let e = Env::new();
    let (dir, copies) = (e.scratch.path().join("saves"), e.root.join("snapshots"));
    std::fs::create_dir_all(&dir).unwrap();
    for n in 0..60 {
        std::fs::write(dir.join(format!("m{n}.sav")), b"the same").unwrap();
    }
    for f in ["a.sav", "z.tmp"] {
        std::fs::write(dir.join(f), b"old").unwrap();
    }
    e.b.saves_set(dir.to_str().unwrap(), 5).unwrap();
    std::thread::scope(|s| {
        s.spawn(|| {
            // once the first file is in the copy, and long before the last one is
            let begun = || std::fs::read_dir(&copies).is_ok_and(|d| d.flatten().any(|c| std::fs::read(c.path().join("data/a.sav")).is_ok_and(|b| b == b"old")));
            while !begun() {
                std::thread::yield_now();
            }
            std::fs::write(dir.join("a.sav"), b"new").unwrap();
            std::fs::rename(dir.join("z.tmp"), dir.join("z.sav")).unwrap();
        });
        e.b.snapshot_now().unwrap();
    });
    let all = e.b.saves_get().unwrap().snapshots;
    assert_eq!(all.len(), 1, "the half old copy is not kept");
    let data = copies.join(&all[0].id).join("data");
    assert_eq!(std::fs::read(data.join("a.sav")).unwrap(), b"new");
    assert_eq!(std::fs::read(data.join("z.sav")).unwrap(), b"old");
}

/// A save is broken and nobody knows since when: the player puts the newest copy back, plays, puts back the one before, and so on.
#[test]
fn looking_for_the_good_copy_loses_none_of_those_still_to_be_tried() {
    let e = Env::new();
    let dir = saves_folder(&e);
    let save = |text: &str| std::fs::write(dir.join("profile.cfg"), text).unwrap();
    let held = |id: &str| std::fs::read_to_string(e.root.join("snapshots").join(id).join("data/profile.cfg")).unwrap();
    let find = |text: &str| e.b.saves_get().unwrap().snapshots.into_iter().find(|s| held(&s.id) == text).map(|s| s.id);
    e.b.saves_set(dir.to_str().unwrap(), 3).unwrap();
    let day = |n: usize| format!("day {n}{}", "!".repeat(n));
    for n in 1..=3 {
        save(&day(n));
        e.b.snapshot_before_launch();
        e.clock.advance(86_400);
    }
    save("broken");
    for n in (1..=3).rev() {
        let id = find(&day(n)).unwrap_or_else(|| panic!("the copy of day {n} is gone"));
        e.b.snapshot_restore(&id).unwrap();
        e.clock.advance(60);
        e.b.snapshot_before_launch();
        save(&format!("saved while trying day {n}{}", "!".repeat(n)));
        e.clock.advance(60);
    }
    assert!(find("broken").is_some(), "the way back to where it began");
    // day 1 was the good one: it stays while the player goes on from it, the others make room
    for n in 1..=4 {
        save(&format!("new day {n}{}", "!".repeat(n)));
        e.b.snapshot_before_launch();
    }
    assert!(find(&day(1)).is_some() && find(&day(2)).is_none() && find(&day(3)).is_none());
}

/// What was played on from after an undo is as worth keeping as any other start of a launch.
#[test]
fn saves_that_came_back_from_an_undo_get_a_copy_of_their_own_at_the_next_launch() {
    let e = Env::new();
    let dir = saves_folder(&e);
    let save = |text: &str| std::fs::write(dir.join("profile.cfg"), text).unwrap();
    let held = |id: &str| std::fs::read_to_string(e.root.join("snapshots").join(id).join("data/profile.cfg")).unwrap();
    let find = |text: &str| e.b.saves_get().unwrap().snapshots.into_iter().find(|s| held(&s.id) == text).map(|s| s.id);
    let back = |text: &str| {
        e.clock.advance(60);
        e.b.snapshot_restore(&find(text).unwrap()).map(drop).unwrap();
    };
    e.b.saves_set(dir.to_str().unwrap(), 2).unwrap();
    save("old");
    e.b.snapshot_before_launch();
    save("newer!");
    back("old");
    back("newer!");
    e.b.snapshot_before_launch();
    save("newest!!");
    back("old");
    back("old");
    back("old");
    assert!(find("newer!").is_some());
}

/// Something (a virus scanner, a backup program) has a file of an old copy open while that copy is to be deleted.
#[cfg(windows)]
#[test]
fn a_copy_is_deleted_whole_or_not_at_all() {
    use std::os::windows::fs::OpenOptionsExt;
    let e = Env::new();
    let dir = saves_folder(&e);
    (0..6).for_each(|n| std::fs::write(dir.join(format!("slot{n}.sav")), b"x").unwrap());
    let whole = snapshot(&dir);
    e.b.saves_set(dir.to_str().unwrap(), 1).unwrap();
    e.b.snapshot_before_launch();
    let id = e.b.saves_get().unwrap().snapshots[0].id.clone();
    let data = e.root.join("snapshots").join(&id).join("data");
    let held = std::fs::OpenOptions::new().read(true).share_mode(3).open(data.join("slot3.sav")).unwrap();
    assert!(e.b.snapshot_delete(&id).is_err());
    assert_eq!(snapshot(&data), whole, "deleting it by hand");
    std::fs::write(dir.join("slot0.sav"), b"later").unwrap();
    e.clock.advance(60);
    e.b.snapshot_before_launch();
    assert_eq!(snapshot(&data), whole, "making room for a newer one");
    drop(held);
    assert_eq!(e.b.snapshot_delete(&id).unwrap().snapshots.len(), 1);
    assert_eq!(std::fs::read_dir(e.root.join("snapshots")).unwrap().count(), 1, "nothing is left of it");
}

#[test]
fn a_copy_with_files_missing_does_not_replace_the_saves() {
    let e = Env::new();
    let dir = saves_folder(&e);
    std::fs::write(dir.join("slot0.sav"), b"x").unwrap();
    e.b.saves_set(dir.to_str().unwrap(), 3).unwrap();
    let id = e.b.snapshot_now().unwrap().snapshots[0].id.clone();
    std::fs::remove_file(e.root.join("snapshots").join(&id).join("data/slot0.sav")).unwrap();
    std::fs::write(dir.join("slot0.sav"), b"current").unwrap();
    let before = snapshot(&dir);
    let said = e.b.snapshot_restore(&id).unwrap_err().message;
    assert!(said.contains("this copy is damaged, 1 of its"), "{said}");
    assert_eq!(snapshot(&dir), before);
    assert_eq!(std::fs::read(dir.join("slot0.sav")).unwrap(), b"current");
}

/// Pressed while a launch is being prepared, each of these would change what that launch has already read, or is about to.
#[test]
fn saves_loadout_and_game_folder_stay_as_they_are_while_the_game_is_being_started() {
    let e = Env::new();
    let dir = saves_folder(&e);
    e.b.saves_set(dir.to_str().unwrap(), 3).unwrap();
    let copy = e.b.snapshot_now().unwrap().snapshots[0].id.clone();
    e.b.loadouts_create("One").unwrap();
    let other = e.b.loadouts_create("Other").unwrap().id;
    let first = e.b.game_status().active_id.unwrap();
    let folder = e.scratch.path().join("second");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("Game.exe"), b"exe").unwrap();
    let exe = folder.join("Game.exe").to_string_lossy().into_owned();
    let second = e.b.add_game_folder(&exe).unwrap().active_id.unwrap();
    e.b.select_install(&first).unwrap();
    let (saves, kept) = (snapshot(&dir), e.b.saves_get().unwrap().snapshots.len());
    for phase in [LaunchPhase::Applying, LaunchPhase::Verifying, LaunchPhase::Starting] {
        e.b.set_launch(super::super::dto::LaunchState { phase, mode: Some(LaunchMode::Modded), message: String::new(), suspect: None });
        for said in [
            e.b.snapshot_restore(&copy).map(drop),
            e.b.loadouts_activate(&other),
            e.b.select_install(&second).map(drop),
            e.b.remove_install(&second).map(drop),
            e.b.add_game_folder(&exe).map(drop),
            e.b.reset_to_stock().map(drop),
        ] {
            assert!(said.unwrap_err().message.contains("The game is being started"), "{phase:?}");
        }
        assert!(matches!(e.b.launch(LaunchMode::Stock), Err(e) if e.message.contains("already in progress")), "the launch on its way is still the only one");
    }
    assert_eq!((snapshot(&dir), e.b.saves_get().unwrap().snapshots.len()), (saves, kept));
    assert!(e.b.loadouts_list().unwrap().iter().all(|l| l.id != other || !l.active));
    assert_eq!(e.b.game_status().active_id.unwrap(), first);
    e.b.set_launch(super::super::dto::LaunchState::idle(""));

    // the other way round: a launch waits for saves that are being put back
    let hold = e.b.hold_launch().unwrap();
    let b = e.b.clone();
    let launch = std::thread::spawn(move || b.launch(LaunchMode::Stock));
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(lock(&e.spawner.started).is_empty() && !launch.is_finished());
    drop(hold);
    launch.join().unwrap().unwrap();
    wait_idle(&e.b);
    assert_eq!(lock(&e.spawner.started).len(), 1);
    e.b.snapshot_restore(&copy).unwrap();
    e.b.reset_to_stock().unwrap();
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
