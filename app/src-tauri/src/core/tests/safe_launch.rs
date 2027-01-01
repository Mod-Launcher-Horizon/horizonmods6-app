//! Safe launch verdicts, and launchers that never start the game.
use super::super::dto::LaunchState;
use super::*;

fn round(e: &Env) -> LaunchState {
    e.b.launch(LaunchMode::Safe).unwrap();
    wait_idle(&e.b);
    e.b.launch_state()
}

#[test]
fn a_game_that_crashes_without_mods_blames_none() {
    let e = Env::new();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    e.mod_on("ann/two", "1.0.0", "b.cfg");
    *lock(&e.spawner.crash_when_exists) = Some("Game.exe".into());
    let s = round(&e);
    assert!(s.message.contains("without any mods too") && s.suspect.is_none(), "{}", s.message);
    assert!(!e.game.join("horizon/a.cfg").exists());
}

#[test]
fn the_last_suspect_is_launched_without_the_other_mods_before_it_is_named() {
    let e = Env::new();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    e.mod_on("ann/two", "1.0.0", "b.cfg");
    *lock(&e.spawner.crash_when_exists) = Some("horizon/b.cfg".into());
    let first = e.b.apply_preview(LaunchMode::Safe).unwrap();
    assert!(first.files_to_write == 0 && first.warnings[0].contains("without any mods"));
    assert!(round(&e).message.contains("normally without mods"));
    assert!(e.b.apply_preview(LaunchMode::Safe).unwrap().files_to_write > 0);
    assert!(round(&e).message.contains("1 suspect left"));
    let s = round(&e);
    assert!(s.message.contains("to be sure") && s.suspect.is_none(), "{}", s.message);
    let s = round(&e);
    assert_eq!(s.suspect.as_deref(), Some("ann/two"));
    assert!(!e.game.join("horizon/a.cfg").exists() && e.game.join("horizon/b.cfg").exists());
}

#[test]
fn a_mod_updated_between_two_safe_launches_is_a_suspect_again() {
    let e = Env::new();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    e.mod_on("ann/two", "1.0.0", "b.cfg");
    *lock(&e.spawner.crash_when_exists) = Some("horizon/bad.cfg".into());
    assert!(round(&e).message.contains("normally without mods"));
    assert!(round(&e).message.contains("1 suspect left"), "ann/one ran fine");
    e.mod_on("ann/one", "1.1.0", "bad.cfg");
    let named = (0..6).find_map(|_| round(&e).suspect);
    assert_eq!(named.as_deref(), Some("ann/one"));
}

#[test]
fn a_search_goes_on_after_the_launcher_was_closed() {
    let mut e = Env::new();
    for (i, name) in ["one", "two", "three", "four"].into_iter().enumerate() {
        e.mod_on(&format!("ann/{name}"), "1.0.0", &format!("{i}.cfg"));
    }
    *lock(&e.spawner.crash_when_exists) = Some("horizon/2.cfg".into());
    let again = |e: &mut Env| {
        e.b = open(&e.root, e.scratch.path(), &e.rec, &e.api, &e.http, &e.procs, &e.spawner);
        e.b.rescan().unwrap();
    };
    again(&mut e);
    assert_eq!((e.b.launch_state().phase, e.b.launch_state().message.as_str()), (LaunchPhase::Idle, ""), "nothing was looked for");
    // closed after every round: without mods, one and two, three, three alone
    let mut named = None;
    for rounds in 1..=4 {
        named = round(&e).suspect;
        again(&mut e);
        let s = e.b.launch_state();
        assert_eq!((s.phase == LaunchPhase::Bisecting, s.message.contains("aunch Safe again")), (rounds < 4, rounds < 4), "{rounds}: {}", s.message);
    }
    assert_eq!(named.as_deref(), Some("ann/three"));

    // given up: a launch with mods, or a reset, ends the search for good
    for end in [|e: &Env| { let _ = e.b.launch(LaunchMode::Modded); wait_idle(&e.b) }, |e: &Env| { e.b.reset_to_stock().unwrap(); }] {
        round(&e);
        end(&e);
        again(&mut e);
        assert_eq!(e.b.launch_state().phase, LaunchPhase::Idle);
    }
}

#[test]
fn a_launcher_that_never_starts_the_game_is_named_and_counts_for_nothing() {
    let e = Env::new();
    let tool = e.scratch.path().join("own-launcher.exe");
    std::fs::write(&tool, b"x").unwrap();
    e.b.launcher_set(tool.to_str().unwrap(), "", false).unwrap();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    for mode in [LaunchMode::Stock, LaunchMode::Modded, LaunchMode::Safe, LaunchMode::Safe] {
        e.b.launch(mode).unwrap();
        wait_idle(&e.b);
        let s = e.b.launch_state();
        assert_eq!(s.phase, LaunchPhase::Failed);
        assert!(s.message.contains("own-launcher.exe") && s.message.contains("did not show up"), "{}", s.message);
        assert!(!e.game.join("horizon/a.cfg").exists() || mode == LaunchMode::Modded, "Safe launch stays at the round without mods");
    }
}
