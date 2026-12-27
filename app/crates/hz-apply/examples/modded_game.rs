//! Puts one mod file into a game folder the way the launcher does, or checks that the folder is stock again. CI uses it to
//! test what the Windows uninstaller leaves behind:
//! `modded_game place <app data>/state <empty folder>` and `modded_game stock <app data>/state <that folder>`.
use hz_apply::*;
use hz_bench::FakeClock;
use hz_kernel::{CancelToken, EventSink, Progress};
use std::path::Path;
use std::sync::Arc;

struct Quiet;
impl EventSink for Quiet {
    fn progress(&self, _: &str, _: Progress) {}
    fn log(&self, _: &str) {}
}
struct NotRunning;
impl RunningProbe for NotRunning {
    fn is_running(&self) -> bool {
        false
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [what, state, game] = &args[..] else { panic!("modded_game place|stock <state> <game>") };
    let (state, game) = (Path::new(state), Path::new(game));
    let (original, added) = (game.join("horizon/a.txt"), game.join("horizon/b.txt"));
    if what == "stock" {
        assert_eq!(std::fs::read(&original).unwrap(), b"original", "the game's own file is back");
        assert!(!added.exists(), "the mod's file is gone");
        return println!("the game is stock");
    }
    std::fs::create_dir_all(game.join("horizon")).unwrap();
    std::fs::create_dir_all(state).unwrap();
    std::fs::write(&original, b"original").unwrap();
    let from = state.join("example");
    std::fs::create_dir_all(&from).unwrap();
    let files = ["a.txt", "b.txt"].map(|n| {
        std::fs::write(from.join(n), b"mod").unwrap();
        PlannedFile { dest: SafePath::parse(&format!("horizon/{n}")).unwrap(), src: from.join(n), ident: "ann/one".into() }
    });
    let plan = Plan { order: vec!["ann/one".into()], mods: vec![("ann/one".into(), "1.0.0".into())], files: files.into(), conflicts: vec![] };
    Deployer::new(game, state, Box::new(NotRunning), Arc::new(FakeClock::new(1))).apply(&plan, &Quiet, &CancelToken::new()).unwrap();
    assert_eq!(std::fs::read(&original).unwrap(), b"mod");
    println!("the game has a mod");
}
