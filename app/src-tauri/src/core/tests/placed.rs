//! What stays in, leaves or comes back to the game folder outside a launch.
use super::super::dto::{DeployMethod, SettingsPatch};
use super::*;

fn notices(e: &Env, kind: &str) -> Vec<String> {
    e.b.vault().notices(true).unwrap().into_iter().filter(|n| n.kind == kind).map(|n| n.body).collect()
}

/// `ident` in the game folder as horizon/<name>, with a release the served index can revoke.
fn placed_mod(e: &Env, ident: &str, name: &str) -> Value {
    let p = PackFolder::new(ident, "1.0.0").file("f.bin", ident.as_bytes()).place("f.bin", Some(&format!("game:/horizon/{name}")));
    let pack = e.pack(p, &format!("{}.hzpack", ident.replace('/', "_")));
    e.b.library_install_from_file(pack.to_str().unwrap()).unwrap();
    e.b.library_set_enabled(ident, true).unwrap();
    release(e, "1.0.0", &pack)
}

fn revoke(e: &Env, seq: u64, ident: &str, mut rel: Value) {
    rel["revoked"] = json!({"at": "2027-01-14T00:00:00Z", "reason": "malware"});
    serve_index(e, seq, json!([{"ident": ident, "releases": [rel]}]), LIVE);
    e.b.index_refresh().unwrap();
}

#[test]
fn a_revoked_mod_leaves_the_game_folder_at_once_and_the_others_stay() {
    let e = Env::new();
    let bad = placed_mod(&e, "ann/bad", "bad.cfg");
    e.mod_on("bob/good", "1.0.0", "good.cfg");
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    assert!(e.game.join("horizon/bad.cfg").exists());

    revoke(&e, 1, "ann/bad", bad);
    e.b.tick();
    assert!(!e.game.join("horizon/bad.cfg").exists(), "gone without a launch");
    assert_eq!(std::fs::read(e.game.join("horizon/good.cfg")).unwrap(), b"bob/good");
    assert!(notices(&e, "files")[0].contains("ann/bad"), "{:?}", notices(&e, "files"));
    e.b.tick();
    assert_eq!(notices(&e, "files").len(), 1, "said once");
}

#[test]
fn a_revocation_while_the_game_runs_is_said_once_and_done_when_it_closes() {
    let e = Env::new();
    let stock = e.snapshot();
    let bad = placed_mod(&e, "ann/bad", "bad.cfg");
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    *lock(&e.procs.0) = vec!["Game.exe".into()];
    revoke(&e, 1, "ann/bad", bad);
    e.b.tick();
    e.b.tick();
    assert!(e.game.join("horizon/bad.cfg").exists());
    let told: Vec<String> = notices(&e, "revoked").into_iter().filter(|n| n.contains("still contains")).collect();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("Close the game"));
    lock(&e.procs.0).clear();
    e.b.tick();
    assert_eq!(e.snapshot(), stock);
}

#[test]
fn an_uninstalled_mod_leaves_the_game_folder_with_it() {
    let e = Env::new();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    e.mod_on("bob/two", "1.0.0", "b.cfg");
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    e.b.library_uninstall("ann/one").unwrap();
    assert!(!e.game.join("horizon/a.cfg").exists());
    assert!(e.game.join("horizon/b.cfg").exists());
    assert!(!e.b.game_status().drift);
}

#[test]
fn a_failed_repair_keeps_the_files_and_a_good_one_replaces_them() {
    let e = Env::new();
    let pack = e.pack(PackFolder::new("ann/one", "1.0.0").file("p.dll", b"MZ good").place("p.dll", Some("game:/horizon/p.dll")), "dl.hzpack");
    reviewed(&e, "ann/one", "1.0.0", &pack);
    let (url, _) = ticket_for(&e, "ann/one", "1.0.0", &pack);
    e.b.catalog_install("ann/one", Some("1.0.0")).unwrap();
    let settled = || wait_until("the transfer", || e.b.transfers_list().iter().all(|t| matches!(t.state, TransferState::Done | TransferState::Failed)));
    settled();
    e.b.library_set_enabled("ann/one", true).unwrap();
    let stored = e.b.staged_dir("ann/one", "1.0.0").join("p.dll");
    std::fs::write(&stored, b"MZ edited").unwrap();

    // the server refuses, then the download breaks: the mod keeps the files it had
    e.api.on("mods/ann/one/versions/1.0.0/download", Err(crate::error::invalid("No.")));
    assert!(e.b.library_repair("ann/one").is_err());
    assert_eq!(std::fs::read(&stored).unwrap(), b"MZ edited");
    ticket_for(&e, "ann/one", "1.0.0", &pack);
    lock(&e.http.0).remove(&url);
    e.b.library_repair("ann/one").unwrap();
    settled();
    assert_eq!(e.b.transfers_list().last().unwrap().state, TransferState::Failed);
    assert!(!e.b.library_list().unwrap()[0].damaged);
    assert_eq!(e.b.enabled_plan_mods().unwrap().len(), 1, "a launch can still read it");

    ticket_for(&e, "ann/one", "1.0.0", &pack);
    e.b.library_repair("ann/one").unwrap();
    settled();
    assert_eq!(std::fs::read(&stored).unwrap(), b"MZ good");
    assert_eq!(std::fs::read_dir(&e.b.dirs.staging).unwrap().count(), 1, "nothing is left beside it");
}

#[test]
fn a_copy_set_aside_when_the_app_stopped_comes_back() {
    let e = Env::new();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    let dir = e.b.staged_dir("ann/one", "1.0.0");
    std::fs::rename(&dir, dir.with_file_name(".old-ann__one@1.0.0")).unwrap();
    e.b.recover_replaced();
    assert!(!e.b.library_list().unwrap()[0].damaged);
}

#[test]
#[cfg(windows)] // the loader is only built for Windows games
fn another_tools_file_in_the_loaders_place_survives_a_reset_and_the_next_launch() {
    let e = Env::new();
    let plug = PackFolder::new("ann/plug", "1.0.0").file("p.dll", b"MZ").place("p.dll", Some("game:/horizon/plugins/p.dll")).plugin("p.dll");
    e.b.library_install_from_file(e.pack(plug, "plug.hzpack").to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/plug", true).unwrap();
    let theirs = e.game.join("xinput1_4.dll");
    for again in [false, true] {
        let _ = std::fs::remove_file(&theirs);
        e.b.launch(LaunchMode::Modded).unwrap();
        wait_idle(&e.b);
        std::fs::remove_file(&theirs).unwrap();
        std::fs::write(&theirs, b"another tool").unwrap();
        if again {
            e.b.launch(LaunchMode::Modded).unwrap();
            wait_idle(&e.b);
        } else {
            e.b.reset_to_stock().unwrap();
        }
        assert_eq!(std::fs::read(&theirs).unwrap(), b"another tool");
        assert!(notices(&e, "files").iter().any(|n| n.starts_with("xinput1_4.dll") && n.contains("left alone")));
    }
}

#[test]
fn copy_keeps_the_stored_files_apart_from_the_game_folder() {
    let e = Env::new();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    e.b.settings_update(SettingsPatch { deploy: Some(DeployMethod::Copy), ..Default::default() }).unwrap();
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    std::fs::write(e.game.join("horizon/a.cfg"), b"edited in the game folder").unwrap();
    assert_eq!(std::fs::read(e.b.staged_dir("ann/one", "1.0.0").join("f.bin")).unwrap(), b"ann/one");
    let old: super::super::dto::StoredSettings = serde_json::from_str(r#"{"deploy":"symlink"}"#).unwrap();
    assert_eq!(old.deploy, DeployMethod::Hardlink, "a setting saved by an older version still reads");
}

#[test]
fn a_moved_game_keeps_its_loadout_and_its_mods_can_be_taken_out() {
    let e = Env::new();
    let stock = e.snapshot();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    let moved = e.scratch.path().join("moved");
    std::fs::rename(&e.game, &moved).unwrap();

    // while the folder is missing, a reset says what it could not reach and forgets nothing
    e.b.reset_to_stock().unwrap();
    assert!(notices(&e, "files")[0].contains("is not there now"));

    let s = e.b.add_game_folder(moved.join("Game.exe").to_str().unwrap()).unwrap();
    assert_eq!(s.installs.len(), 1);
    assert!(e.b.library_list().unwrap()[0].enabled, "the loadout came along");
    assert!(!s.drift);
    assert!(notices(&e, "files").iter().any(|n| n.starts_with("The game moved from")));
    e.b.reset_to_stock().unwrap();
    assert_eq!(snapshot(&moved), stock);
}

/// The drive was unplugged while mods went in or came out, and got another letter when it came back.
#[test]
fn a_launch_or_a_reset_that_stopped_halfway_is_finished_where_the_game_is_now() {
    for reset in [false, true] {
        let e = Env::new();
        std::fs::create_dir_all(e.game.join("horizon")).unwrap();
        std::fs::write(e.game.join("horizon/own.cfg"), b"original").unwrap();
        let stock = e.snapshot();
        e.mod_on("ann/one", "1.0.0", "new.cfg");
        e.mod_on("ann/two", "1.0.0", "own.cfg");
        e.b.launch(LaunchMode::Modded).unwrap();
        wait_idle(&e.b);
        let record = hz_apply::ledgers(&e.root.join("state"))[0].0.join(hz_apply::LEDGER_FILE);
        let text = std::fs::read_to_string(&record).unwrap();
        if reset {
            std::fs::write(&record, text + "{\"t\":\"reset_begin\",\"ts\":1}\n").unwrap();
            std::fs::remove_file(e.game.join("horizon/new.cfg")).unwrap();
        } else {
            let (before, _) = text.trim_end().rsplit_once('\n').unwrap();
            std::fs::write(&record, format!("{before}\n")).unwrap();
        }
        let moved = e.scratch.path().join("other-letter");
        std::fs::rename(&e.game, &moved).unwrap();

        e.b.add_game_folder(moved.to_str().unwrap()).unwrap();
        assert_eq!(snapshot(&moved), stock, "{reset}: {:?}", notices(&e, "files"));
        assert!(notices(&e, "recovery")[0].contains(if reset { "was finished" } else { "was interrupted" }), "{:?}", notices(&e, "recovery"));
        e.b.launch(LaunchMode::Modded).unwrap();
        wait_idle(&e.b);
        assert_eq!(std::fs::read(moved.join("horizon/own.cfg")).unwrap(), b"ann/two");
        assert!(e.b.reset_to_stock().unwrap().is_empty());
        assert_eq!(snapshot(&moved), stock);
    }
}

/// A store, or the person, moves the game to another drive while no mods are in it; what a store does not know may stay behind.
#[test]
fn a_game_moved_without_mods_in_it_keeps_its_loadouts() {
    for (by_store, left_behind) in [(true, false), (true, true), (false, false)] {
        let e = Env::new();
        e.b.select_install(&e.b.game_status().active_id.unwrap()).unwrap();
        e.mod_on("ann/one", "1.0.0", "a.cfg");
        let l = e.b.loadouts_create("Weekend").unwrap();
        e.b.loadouts_activate(&l.id).unwrap();
        e.b.library_set_enabled("ann/one", true).unwrap();
        if left_behind {
            e.b.launch(LaunchMode::Modded).unwrap();
            wait_idle(&e.b);
        }
        let moved = e.scratch.path().join("other/game");
        std::fs::create_dir_all(&moved).unwrap();
        for f in ["Game.exe", "original.dat"] {
            std::fs::rename(e.game.join(f), moved.join(f)).unwrap();
        }
        if !left_behind {
            std::fs::remove_dir_all(&e.game).unwrap();
        }
        let s = if by_store {
            let item = json!({"AppName": "PLACEHOLDER", "InstallLocation": moved.display().to_string()});
            std::fs::write(e.scratch.path().join("pd/Epic/EpicGamesLauncher/Data/Manifests/a.item"), item.to_string()).unwrap();
            e.b.rescan().unwrap()
        } else {
            e.b.add_game_folder(moved.to_str().unwrap()).unwrap()
        };
        assert_eq!(s.installs.len(), 1);
        let all: Vec<_> = e.b.loadouts_list().unwrap().into_iter().map(|l| (l.name, l.active, l.enabled_count)).collect();
        assert_eq!(all, [("Default".to_owned(), false, 1), ("Weekend".to_owned(), true, 1)], "by the store: {by_store}");
        let told = notices(&e, "game");
        assert!(told.len() == 1 && told[0].contains("Your loadouts go on there"), "{told:?}");
        e.b.rescan().unwrap();
        assert_eq!(notices(&e, "game").len(), 1, "said once");
        e.b.reset_to_stock().unwrap();
        assert!(!e.game.join("horizon").exists(), "mods that stayed behind can still be taken out");
    }
}

/// A second game folder is not a moved one while the first still holds the game, or is on a drive that is not there.
#[test]
fn a_second_game_folder_takes_no_loadouts_from_one_that_may_come_back() {
    let e = Env::new();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    let second = e.scratch.path().join("second");
    std::fs::create_dir_all(&second).unwrap();
    std::fs::write(second.join("Game.exe"), b"exe").unwrap();
    let away = if cfg!(windows) { ('D'..='Z').map(|c| format!("{c}:\\")).find(|d| !Path::new(d).exists()).unwrap() + "game" } else { "/not-mounted/game".to_owned() };
    e.b.vault().add_game(&away, "manual", None).unwrap();
    e.b.add_game_folder(second.to_str().unwrap()).unwrap();
    assert_eq!(e.b.vault().games().unwrap().len(), 3);
    assert!(!e.b.library_list().unwrap()[0].enabled, "the second folder starts with a loadout of its own");
}

#[test]
fn a_missing_game_folder_is_named_when_another_install_takes_its_place() {
    let e = Env::new();
    let second = e.scratch.path().join("second");
    std::fs::create_dir_all(&second).unwrap();
    std::fs::write(second.join("Game.exe"), b"exe").unwrap();
    e.b.add_game_folder(second.join("Game.exe").to_str().unwrap()).unwrap();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    let away = e.scratch.path().join("away");
    std::fs::rename(&second, &away).unwrap();
    e.b.rescan().unwrap();
    e.b.rescan().unwrap();
    let told = notices(&e, "game");
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("second") && told[0].contains("is not there now"));

    // a stock launch of the other install leaves the record of the first one alone
    e.b.launch(LaunchMode::Stock).unwrap();
    wait_idle(&e.b);
    std::fs::rename(&away, &second).unwrap();
    let s = e.b.rescan().unwrap();
    assert_eq!(s.installs.iter().find(|i| Some(&i.id) == s.active_id.as_ref()).unwrap().path, second.display().to_string());
    assert!(second.join("horizon/a.cfg").exists() && !s.drift);
    e.b.reset_to_stock().unwrap();
    assert!(!second.join("horizon").exists());
}

#[test]
fn the_options_of_the_mods_that_stay_are_placed_again_with_them() {
    let e = Env::new();
    let bad = placed_mod(&e, "ann/bad", "bad.cfg");
    let p = PackFolder::new("bob/good", "1.0.0")
        .field("tunables", json!([{"key": "rain", "label": "Rain", "kind": "toggle", "default": false}]))
        .file("f.bin", b"good")
        .place("f.bin", Some("game:/horizon/good.cfg"));
    let pack = e.pack(p, "good.hzpack");
    e.b.library_install_from_file(pack.to_str().unwrap()).unwrap();
    e.b.library_set_enabled("bob/good", true).unwrap();
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    let options = e.game.join("horizon/options/bob__good.json");
    assert!(options.exists());
    revoke(&e, 1, "ann/bad", bad);
    e.b.tick();
    assert!(!e.game.join("horizon/bad.cfg").exists());
    assert!(options.exists(), "the game started without HorizonMods still finds the options");
}
