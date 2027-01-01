//! Choosing, removing and recognising game folders.
use super::*;

fn folder(e: &Env, name: &str) -> PathBuf {
    let dir = e.scratch.path().join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Game.exe"), b"exe").unwrap();
    dir
}

#[test]
fn a_picked_program_that_is_not_the_game_is_refused() {
    let e = Env::new();
    let dir = folder(&e, "tools");
    std::fs::write(dir.join("setup.exe"), b"MZ an installer").unwrap();
    let before = e.b.game_status().active_id;
    let err = e.b.add_game_folder(dir.join("setup.exe").to_str().unwrap()).unwrap_err();
    assert!(err.message.contains("does not look like the game"), "{}", err.message);
    assert_eq!(e.b.game_status().active_id, before);
    assert_eq!(e.b.vault().games().unwrap().len(), 1, "nothing was remembered");
}

#[test]
fn a_folder_added_by_mistake_can_be_removed_with_what_was_put_in_it() {
    let e = Env::new();
    let first = e.b.game_status().active_id.unwrap();
    assert!(e.b.remove_install(&first).unwrap_err().message.contains("found this install by itself"));

    let dir = folder(&e, "wrong");
    let s = e.b.add_game_folder(dir.to_str().unwrap()).unwrap();
    let wrong = s.active_id.unwrap();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    assert!(dir.join("horizon/a.cfg").exists());

    let s = e.b.remove_install(&wrong).unwrap();
    assert_eq!((s.installs.len(), s.active_id), (1, Some(first)));
    assert!(dir.join("Game.exe").exists() && !dir.join("horizon").exists(), "the mods left, the game stayed");
    assert_eq!(e.b.rescan().unwrap().installs.len(), 1, "and it does not come back");
    assert!(e.b.remove_install(&wrong).is_err());
}

/// Windows does not tell letter case apart, and a junction leads to the same files: a second record of one folder would take the
/// mods of the first for the game's own files.
#[cfg(windows)]
#[test]
fn a_game_folder_picked_again_in_other_letters_or_through_a_junction_is_the_one_that_is_listed() {
    let e = Env::new();
    let dir = folder(&e, "My Game");
    let added = e.b.add_game_folder(dir.join("Game.exe").to_str().unwrap()).unwrap();
    let paths = |s: &super::dto::GameStatus| s.installs.iter().map(|i| i.path.clone()).collect::<Vec<_>>();
    assert_eq!(added.installs.len(), 2);
    assert!(paths(&added).contains(&dir.display().to_string()), "no prefix in the stored path");

    let link = e.scratch.path().join("link");
    hz_apply::make_junction(&link, &dir).unwrap();
    for again in [e.scratch.path().join("MY GAME").join("game.EXE"), link.join("Game.exe"), link.clone()] {
        let s = e.b.add_game_folder(again.to_str().unwrap()).unwrap();
        assert_eq!((paths(&s), &s.active_id), (paths(&added), &added.active_id), "{}", again.display());
    }
}

#[test]
fn a_build_without_the_hook_is_said_for_mods_that_need_it() {
    use base64::Engine;
    use ed25519_dalek::{Signer, SigningKey};
    let e = Env::new();
    let atlas = |hooks: Value| {
        let version = e.b.game_status().installs[0].build.clone().unwrap_or_default();
        let a = json!({"schema":1,"game":"horizon","issuedAt":"2026-12-01T00:00:00Z","builds":[{"id":"b1","exeVersion": if version.is_empty() { "9.9.9.9".to_owned() } else { version },"hooks": hooks}]});
        let sig = SigningKey::from_bytes(&[0x44; 32]).sign(hz_atlas::canon::canonical_json(&a).as_bytes());
        e.api.on("atlas", Ok(json!({"atlas": a, "keyId": hz_atlas::keys::DEV_KEY_ID, "signature": base64::engine::general_purpose::STANDARD.encode(sig.to_bytes())}).to_string()));
        e.b.refresh_atlas().unwrap();
    };
    let plug = PackFolder::new("ann/plug", "1.0.0").file("p.dll", b"MZ").place("p.dll", Some("game:/horizon/plugins/p.dll")).plugin("p.dll");
    e.b.library_install_from_file(e.pack(plug, "plug.hzpack").to_str().unwrap()).unwrap();
    e.b.library_set_enabled("ann/plug", true).unwrap();
    e.mod_on("bob/textures", "1.0.0", "b.cfg");
    let warned = || e.b.apply_preview(LaunchMode::Modded).unwrap().warnings.into_iter().filter(|w| w.contains("hooks into the game")).collect::<Vec<_>>();
    assert!(warned().is_empty(), "without the list nothing is claimed");
    atlas(json!([]));
    let w = warned();
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].starts_with("ann/plug"));
}
