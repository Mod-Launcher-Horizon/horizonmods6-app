//! Files that another program has open while mods go in or come out.
#![cfg(windows)]
mod support;

use hz_apply::{Deployer, Plan, PlanMod};
use hz_bench::{FakeClock, PackFolder, TempGame};
use hz_kernel::{CancelToken, EventSink, Progress};
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::{JoinHandle, sleep, spawn};
use std::time::Duration;
use support::*;

/// Opens the file the way a scanner or a backup does, and lets go after a while.
fn hold(path: PathBuf, ms: u64) -> JoinHandle<()> {
    let file = std::fs::File::options().read(true).share_mode(3).open(path).unwrap();
    spawn(move || {
        sleep(Duration::from_millis(ms));
        drop(file);
    })
}

/// A game with one file of its own, which the second mod replaces.
fn game() -> (TempGame, Plan) {
    let t = TempGame::new();
    t.write("horizon/own.bin", b"original");
    let one = |ident: &str, file: &str| -> PlanMod { stage_pack(&t, PackFolder::new(ident, "1.0.0").file("f", ident.as_bytes()).place("f", Some(&format!("game:/horizon/{file}"))), file) };
    let plan = hz_apply::plan(&[one("ann/new", "new.bin"), one("bob/over", "own.bin")]).unwrap();
    (t, plan)
}

fn deployer(t: &TempGame) -> Deployer {
    Deployer::new(&t.root, &t.state, Box::new(Probe(false)), Arc::new(FakeClock::new(1_000)))
}

#[test]
fn a_file_another_program_has_open_for_a_moment_holds_up_neither_an_apply_nor_a_reset() {
    let (t, plan) = game();
    let stock = t.snapshot();
    let scanner = hold(t.root.join("horizon/own.bin"), 700);
    deployer(&t).apply(&plan, &Quiet, &CancelToken::new()).unwrap();
    scanner.join().unwrap();
    assert_eq!(t.read("horizon/own.bin").unwrap(), b"bob/over");
    for file in ["horizon/new.bin", "horizon/own.bin"] {
        deployer(&t).apply(&plan, &Quiet, &CancelToken::new()).unwrap();
        let scanner = hold(t.root.join(file), 700);
        deployer(&t).reset_to_stock().unwrap();
        scanner.join().unwrap();
        assert_eq!(t.snapshot(), stock, "{file}");
    }
}

#[test]
fn mods_that_could_not_be_taken_out_again_are_said_to_be_there_still() {
    /// Opens the first mod's file as soon as it is in the game folder, and keeps what is said.
    struct Says(PathBuf, Mutex<Option<std::fs::File>>, Mutex<String>);
    impl EventSink for Says {
        fn progress(&self, _: &str, _: Progress) {
            let mut open = self.1.lock().unwrap();
            if open.is_none() {
                *open = std::fs::File::options().read(true).share_mode(3).open(&self.0).ok();
            }
        }
        fn log(&self, message: &str) {
            self.2.lock().unwrap().push_str(message);
        }
    }
    let (t, plan) = game();
    let stock = t.snapshot();
    let own = std::fs::File::options().read(true).share_mode(3).open(t.root.join("horizon/own.bin")).unwrap();
    let says = Says(t.root.join("horizon/new.bin"), Mutex::default(), Mutex::default());
    assert!(deployer(&t).apply(&plan, &says, &CancelToken::new()).is_err());
    let said = says.2.into_inner().unwrap();
    assert!(said.contains("new.bin") && said.contains("still in the game folder") && said.contains("Reset to stock"), "{said}");
    drop((own, says.1));
    deployer(&t).reset_to_stock().unwrap();
    assert_eq!(t.snapshot(), stock);
}
