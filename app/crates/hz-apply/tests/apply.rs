mod support;
use hz_apply::*;
use hz_bench::FakeClock;
use hz_kernel::{CancelToken, EventSink, Progress};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use support::*;

#[test]
fn normal_apply_places_files_backs_up_originals_and_resets_exactly() {
    let f = fixture();
    let d = deployer(&f, None);
    let r = apply(&d, &f).unwrap();
    assert_eq!((r.placed, r.backed_up), (3, 1));
    assert_eq!(f.t.read("horizon/lib/a.dll").unwrap(), b"A-DLL");
    assert_eq!(f.t.read("horizon/new/deep/y.dat").unwrap(), b"DEEP");
    assert_eq!(f.t.read("horizon/cfg/keep.ini").unwrap(), b"KEEP");
    assert_eq!(f.t.read("horizon/cfg/same.cfg").unwrap(), b"B-CFG", "later mod wins");
    assert!(matches!(d.state().unwrap(), LedgerState::Applied { files: 3, .. }));
    assert!(d.verify(true).unwrap().is_empty());

    assert_eq!(d.reset_to_stock().unwrap(), Undone { files: 4, kept: vec![], lost: vec![] });
    assert_eq!(f.t.snapshot(), f.stock);
    assert_eq!(d.state().unwrap(), LedgerState::Stock);
    assert_eq!(d.recover().unwrap(), Recovery::Clean);
}

#[test]
fn plan_reports_conflicts() {
    let f = fixture();
    assert_eq!(f.plan.conflicts.len(), 1);
    let c = &f.plan.conflicts[0];
    assert_eq!((c.dest.as_str(), c.winner.as_str(), c.losers.as_slice()), ("horizon/cfg/same.cfg", "bob/mod-b", ["alice/mod-a".to_string()].as_slice()));
}

#[test]
fn applying_again_replaces_the_previous_deployment() {
    let f = fixture();
    let d = deployer(&f, None);
    apply(&d, &f).unwrap();
    apply(&d, &f).unwrap();
    assert_eq!(f.t.read("horizon/lib/a.dll").unwrap(), b"A-DLL");
    d.reset_to_stock().unwrap();
    assert_eq!(f.t.read("horizon/lib/a.dll").unwrap(), b"ORIGINAL-A", "the original, not the first deployment, is restored");
    assert_eq!(f.t.snapshot(), f.stock);
}

#[test]
fn cross_volume_fallback_copies_and_still_resets() {
    let f = fixture();
    let d = deployer(&f, Some(FlakyFs::new(None, false, true)));
    let r = apply(&d, &f).unwrap();
    assert_eq!(r.linked, 0);
    assert_eq!(f.t.read("horizon/lib/a.dll").unwrap(), b"A-DLL");
    d.reset_to_stock().unwrap();
    assert_eq!(f.t.snapshot(), f.stock);
}

#[test]
fn links_are_used_when_possible() {
    let f = fixture();
    assert_eq!(apply(&deployer(&f, None), &f).unwrap().linked, 2, "all but the .cfg file, which people edit");
}

#[test]
fn reset_works_from_the_ledger_alone() {
    let f = fixture();
    let d = deployer(&f, None);
    apply(&d, &f).unwrap();
    std::fs::remove_dir_all(&f.t.staging).unwrap();
    let n = reset_to_stock(&f.t.state, &Probe(false), &RealFs, &FakeClock::new(5)).unwrap();
    assert_eq!(n.files, 4);
    assert_eq!(f.t.snapshot(), f.stock);
}

/// A process crash at every possible mutation, then recover; and separately, then reset.
#[test]
fn crash_at_every_step_then_recover_or_reset_restores_stock() {
    let probe_run = fixture();
    let counter = FlakyFs::new(None, false, false);
    let ops = counter.ops.clone();
    apply(&deployer(&probe_run, Some(counter)), &probe_run).unwrap();
    let total = ops.load(Ordering::SeqCst);
    assert!(total > 10);

    for n in 0..total {
        for use_recover in [true, false] {
            let f = fixture();
            let crashed = apply(&deployer(&f, Some(FlakyFs::new(Some(n), true, false))), &f);
            assert!(crashed.is_err(), "crash at op {n} must surface");
            let d = deployer(&f, None);
            if use_recover {
                assert_ne!(d.recover().unwrap(), Recovery::StillApplied, "crash at {n}");
            } else {
                d.reset_to_stock().unwrap();
            }
            assert_eq!(f.t.snapshot(), f.stock, "crash at op {n}, recover={use_recover}");
            assert_eq!(d.state().unwrap(), LedgerState::Stock);
        }
    }
}

/// A plain I/O error (not a crash) must be rolled back by apply itself.
#[test]
fn non_fatal_error_at_every_step_rolls_back_inline() {
    for n in 0..30 {
        let f = fixture();
        let r = apply(&deployer(&f, Some(FlakyFs::new(Some(n), false, false))), &f);
        if r.is_ok() {
            continue;
        }
        assert_eq!(f.t.snapshot(), f.stock, "error at op {n}");
        assert_eq!(deployer(&f, None).state().unwrap(), LedgerState::Stock);
    }
}

/// The recovery itself may be interrupted any number of times.
#[test]
fn crash_during_recovery_is_survivable() {
    for crash_at in 0..14 {
        let f = fixture();
        assert!(apply(&deployer(&f, Some(FlakyFs::new(Some(14), true, false))), &f).is_err());
        let _ = deployer(&f, Some(FlakyFs::new(Some(crash_at), true, false))).recover();
        let _ = deployer(&f, Some(FlakyFs::new(Some(crash_at / 2), true, false))).reset_to_stock();
        deployer(&f, None).recover().unwrap();
        assert_eq!(f.t.snapshot(), f.stock, "recovery crashed at {crash_at}");
    }
}

#[test]
fn crash_while_replacing_an_existing_deployment_ends_in_stock() {
    for n in 0..40 {
        let f = fixture();
        apply(&deployer(&f, None), &f).unwrap();
        let _ = apply(&deployer(&f, Some(FlakyFs::new(Some(n), true, false))), &f);
        deployer(&f, None).recover().unwrap();
        let st = deployer(&f, None).state().unwrap();
        if st == LedgerState::Stock {
            assert_eq!(f.t.snapshot(), f.stock, "crash at {n}");
        } else {
            assert!(matches!(st, LedgerState::Applied { .. }), "completed apply stays applied");
            deployer(&f, None).reset_to_stock().unwrap();
            assert_eq!(f.t.snapshot(), f.stock, "crash at {n}");
        }
    }
}

#[test]
fn torn_ledger_tail_is_tolerated() {
    let f = fixture();
    assert!(apply(&deployer(&f, Some(FlakyFs::new(Some(9), true, false))), &f).is_err());
    let lp = f.t.state.join(LEDGER_FILE);
    let mut text = std::fs::read_to_string(&lp).unwrap();
    text.push_str("{\"t\":\"place\",\"dest\":\"hori");
    std::fs::write(&lp, text).unwrap();
    deployer(&f, None).recover().unwrap();
    assert_eq!(f.t.snapshot(), f.stock);
}

#[test]
fn refuses_while_the_game_runs() {
    let f = fixture();
    let d = Deployer::new(&f.t.root, &f.t.state, Box::new(Probe(true)), Arc::new(FakeClock::new(1)));
    assert!(matches!(apply(&d, &f), Err(ApplyError::GameRunning)));
    assert!(matches!(d.recover(), Err(ApplyError::GameRunning)));
    assert!(matches!(d.reset_to_stock(), Err(ApplyError::GameRunning)));
    assert_eq!(f.t.snapshot(), f.stock);
}

#[test]
fn two_applies_cannot_overlap() {
    struct Reenter<'a>(&'a Deployer, &'a Fix);
    impl EventSink for Reenter<'_> {
        fn progress(&self, _: &str, _: Progress) {
            assert!(matches!(self.0.apply(&self.1.plan, &Quiet, &CancelToken::new()), Err(ApplyError::Busy)));
        }
        fn log(&self, _: &str) {}
    }
    let f = fixture();
    let d = deployer(&f, None);
    d.apply(&f.plan, &Reenter(&d, &f), &CancelToken::new()).unwrap();
    apply(&d, &f).unwrap();
}

#[test]
fn cancel_rolls_back() {
    let f = fixture();
    let cancel = CancelToken::new();
    cancel.cancel();
    assert!(matches!(deployer(&f, None).apply(&f.plan, &Quiet, &cancel), Err(ApplyError::Cancelled)));
    assert_eq!(f.t.snapshot(), f.stock);
}

#[test]
fn directory_in_the_way_is_an_error_and_rolls_back() {
    let f = fixture();
    std::fs::create_dir_all(f.t.root.join("horizon/cfg/same.cfg")).unwrap();
    let stock = f.t.snapshot();
    assert!(matches!(apply(&deployer(&f, None), &f), Err(ApplyError::Invalid(_))));
    assert_eq!(f.t.snapshot(), stock);
}

#[test]
fn verify_detects_drift() {
    let f = fixture();
    let d = deployer(&f, Some(FlakyFs::new(None, false, true))); // copies, so edits do not touch staging
    assert!(matches!(d.verify(false), Err(ApplyError::Invalid(_))), "nothing applied yet");
    apply(&d, &f).unwrap();
    assert!(d.verify(true).unwrap().is_empty());

    let victim = f.t.root.join("horizon/new/deep/y.dat");
    let mtime = std::fs::metadata(&victim).unwrap().modified().unwrap();
    std::fs::write(&victim, b"DEEX").unwrap(); // same size, different content
    let file = std::fs::OpenOptions::new().write(true).open(&victim).unwrap();
    file.set_modified(mtime).unwrap();
    drop(file);
    assert!(d.verify(false).unwrap().is_empty(), "quick check cannot see it");
    let deep = d.verify(true).unwrap();
    assert_eq!(deep.len(), 1);
    assert_eq!(deep[0].kind, DriftKind::ContentDiffers);

    std::fs::write(f.t.root.join("horizon/lib/a.dll"), b"longer than before").unwrap();
    std::fs::remove_file(f.t.root.join("horizon/cfg/same.cfg")).unwrap();
    let kinds: Vec<_> = d.verify(false).unwrap().into_iter().map(|x| (x.dest.as_str().to_owned(), x.kind)).collect();
    assert!(kinds.contains(&("horizon/lib/a.dll".into(), DriftKind::SizeChanged)));
    assert!(kinds.contains(&("horizon/cfg/same.cfg".into(), DriftKind::Missing)));
}

#[test]
fn tampered_ledger_with_unsafe_path_is_refused() {
    let f = fixture();
    apply(&deployer(&f, None), &f).unwrap();
    let lp = f.t.state.join(LEDGER_FILE);
    let text = std::fs::read_to_string(&lp).unwrap().replace("horizon/lib/a.dll", "../outside.dll");
    std::fs::write(&lp, text).unwrap();
    assert!(deployer(&f, None).reset_to_stock().is_err());
}

/// Another tool put its own file where a mod's file was: it is never deleted.
#[test]
fn a_file_that_is_no_longer_the_placed_one_is_kept() {
    let f = fixture();
    let d = deployer(&f, None);
    apply(&d, &f).unwrap();
    let replace = |rel: &str, bytes: &[u8]| {
        std::fs::remove_file(f.t.root.join(rel)).unwrap(); // a new file, not an edit of the linked one
        f.t.write(rel, bytes);
    };
    replace("horizon/new/deep/y.dat", b"another tool's data");
    replace("horizon/lib/a.dll", b"another tool's dll");
    let undone = d.reset_to_stock().unwrap();
    assert_eq!(f.t.read("horizon/lib/a.dll").unwrap(), b"ORIGINAL-A", "the original still goes back");
    let mut kept: Vec<_> = undone.kept.iter().map(|k| (k.dest.as_str().to_owned(), std::fs::read(k.moved_to.as_ref().unwrap()).unwrap())).collect();
    kept.sort();
    assert_eq!(kept, [("horizon/lib/a.dll".to_owned(), b"another tool's dll".to_vec()), ("horizon/new/deep/y.dat".to_owned(), b"another tool's data".to_vec())]);
    assert_eq!(d.state().unwrap(), LedgerState::Stock);
}

/// Outside the mods' own folder a foreign file stays exactly where the other tool put it.
#[test]
fn a_foreign_file_in_the_games_own_folder_is_left_in_place() {
    let f = fixture();
    let staged = f.t.staging.join("loader");
    std::fs::create_dir_all(&staged).unwrap();
    std::fs::write(staged.join("proxy.dll"), b"OURS").unwrap();
    let rule = PlaceRule { src: SafePath::parse("proxy.dll").unwrap(), dest: Some(SafePath::parse("proxy.dll").unwrap()), dest_dir: false };
    let p = plan(&[PlanMod { ident: "loader".into(), rev: "1.0.0".into(), staged, place: vec![rule], needs: vec![] }]).unwrap();
    let d = deployer(&f, None);
    d.apply(&p, &Quiet, &CancelToken::new()).unwrap();
    std::fs::remove_file(f.t.root.join("proxy.dll")).unwrap();
    f.t.write("proxy.dll", b"THEIRS, and longer");
    let undone = d.reset_to_stock().unwrap();
    assert_eq!(undone.kept, [Kept { dest: SafePath::parse("proxy.dll").unwrap(), moved_to: None, again: false }]);
    assert_eq!(f.t.read("proxy.dll").unwrap(), b"THEIRS, and longer");

    // our own file, only touched (another time, the same bytes), still goes
    std::fs::remove_file(f.t.root.join("proxy.dll")).unwrap();
    d.apply(&p, &Quiet, &CancelToken::new()).unwrap();
    std::fs::OpenOptions::new().write(true).open(f.t.root.join("proxy.dll")).unwrap().set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(9)).unwrap();
    assert!(d.reset_to_stock().unwrap().kept.is_empty());
    assert_eq!(f.t.snapshot(), f.stock);
}

#[test]
fn copies_share_nothing_with_the_stored_files() {
    let f = fixture();
    let d = deployer(&f, None).copy_only(true);
    assert_eq!(apply(&d, &f).unwrap().linked, 0);
    let src = f.plan.files.iter().find(|p| p.dest.as_str() == "horizon/new/deep/y.dat").unwrap().src.clone();
    std::fs::write(f.t.root.join("horizon/new/deep/y.dat"), b"changed in the game folder").unwrap();
    assert_eq!(std::fs::read(src).unwrap(), b"DEEP");
}

#[test]
fn each_game_folder_has_its_own_ledger() {
    let f = fixture();
    let other = f.t.root.with_file_name("other-game");
    std::fs::create_dir_all(&other).unwrap();
    let second = || Deployer::new(&other, &f.t.state, Box::new(Probe(false)), Arc::new(FakeClock::new(2)));
    apply(&deployer(&f, None), &f).unwrap();
    second().apply(&f.plan, &Quiet, &CancelToken::new()).unwrap();
    assert!(f.t.root.join("horizon/new/deep/y.dat").exists(), "the first game keeps its mods");
    assert_eq!(ledgers(&f.t.state).len(), 2);

    deployer(&f, None).reset_to_stock().unwrap();
    assert_eq!(f.t.snapshot(), f.stock);
    assert!(matches!(second().state().unwrap(), LedgerState::Applied { .. }), "and the second one is still known");
    second().reset_to_stock().unwrap();
    assert_eq!(std::fs::read_dir(&other).unwrap().count(), 0);
}

#[test]
fn a_missing_game_folder_keeps_its_ledger_and_a_moved_game_takes_it_over() {
    let f = fixture();
    apply(&deployer(&f, None), &f).unwrap();
    let moved = f.t.root.with_file_name("moved-game");
    std::fs::rename(&f.t.root, &moved).unwrap();
    assert!(matches!(deployer(&f, None).reset_to_stock(), Err(ApplyError::GameMissing(_))));
    assert_eq!(ledgers(&f.t.state).len(), 1, "nothing is forgotten");

    let elsewhere = f.t.root.with_file_name("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    assert_eq!(adopt_moved(&f.t.state, &elsewhere).unwrap(), None, "a folder without the placed files is another game");

    assert_eq!(adopt_moved(&f.t.state, &moved).unwrap(), Some(f.t.root.clone()));
    assert_eq!(adopt_moved(&f.t.state, &moved).unwrap(), None);
    let d = Deployer::new(&moved, &f.t.state, Box::new(Probe(false)), Arc::new(FakeClock::new(3)));
    assert!(d.verify(false).unwrap().is_empty());
    d.reset_to_stock().unwrap();
    std::fs::rename(&moved, &f.t.root).unwrap();
    assert_eq!(f.t.snapshot(), f.stock);
}

/// The Ledger of a second game folder is stored under that folder's name, so it has to move with the game.
#[test]
fn a_moved_second_game_takes_its_ledger_over_too() {
    let f = fixture();
    let (other, moved) = (f.t.root.with_file_name("other-game"), f.t.root.with_file_name("other-moved"));
    std::fs::create_dir_all(&other).unwrap();
    let at = |root: &std::path::Path| Deployer::new(root, &f.t.state, Box::new(Probe(false)), Arc::new(FakeClock::new(2)));
    apply(&deployer(&f, None), &f).unwrap();
    at(&other).apply(&f.plan, &Quiet, &CancelToken::new()).unwrap();
    std::fs::rename(&other, &moved).unwrap();
    assert_eq!(adopt_moved(&f.t.state, &moved).unwrap(), Some(other.clone()));
    assert_eq!(ledgers(&f.t.state).len(), 2);
    at(&moved).reset_to_stock().unwrap();
    assert_eq!(std::fs::read_dir(&moved).unwrap().count(), 0);
    assert!(matches!(deployer(&f, None).state().unwrap(), LedgerState::Applied { .. }), "the first game is untouched");
}

/// A folder link at `link` to `target`: a junction on Windows (no special rights needed), a symlink elsewhere. False when this
/// system can't make one, and the test has nothing to check.
fn link_dir(link: &std::path::Path, target: &std::path::Path) -> bool {
    #[cfg(windows)]
    let made = std::process::Command::new("cmd").arg("/C").arg("mklink").arg("/J").arg(link).arg(target).output().is_ok_and(|o| o.status.success());
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(target, link).is_ok();
    made
}

fn unlink_dir(link: &std::path::Path) {
    std::fs::remove_dir(link).or_else(|_| std::fs::remove_file(link)).unwrap();
}

/// A junction swapped in for the folder that changed files are kept in is not followed: nothing leaves the game folder, and
/// the record stays so the reset can finish once it is gone.
#[test]
fn a_junction_as_the_kept_folder_is_not_followed() {
    let f = fixture();
    let d = deployer(&f, None);
    apply(&d, &f).unwrap();
    std::fs::remove_file(f.t.root.join("horizon/new/deep/y.dat")).unwrap();
    f.t.write("horizon/new/deep/y.dat", b"another tool's data");
    let outside = f.t.root.with_file_name("outside");
    std::fs::create_dir_all(&outside).unwrap();
    if !link_dir(&f.t.root.join(".hz-kept"), &outside) {
        return;
    }
    let err = d.reset_to_stock().unwrap_err();
    assert!(matches!(err, ApplyError::UnsafeContent(_)), "{err}");
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0, "nothing was moved out of the game folder");
    assert_eq!(d.state().unwrap(), LedgerState::ResetInProgress);

    unlink_dir(&f.t.root.join(".hz-kept"));
    let undone = d.reset_to_stock().unwrap();
    assert_eq!(std::fs::read(undone.kept[0].moved_to.as_ref().unwrap()).unwrap(), b"another tool's data");
    assert_eq!(f.t.read("horizon/lib/a.dll").unwrap(), b"ORIGINAL-A");
}

/// The same for the folder the originals wait in: an original is never brought back through a junction.
#[test]
fn a_junction_as_the_backup_folder_is_not_followed() {
    let f = fixture();
    let d = deployer(&f, None);
    apply(&d, &f).unwrap();
    let outside = f.t.root.with_file_name("outside");
    std::fs::rename(f.t.root.join(".hz-backup"), &outside).unwrap();
    if !link_dir(&f.t.root.join(".hz-backup"), &outside) {
        return;
    }
    let err = d.reset_to_stock().unwrap_err();
    assert!(matches!(err, ApplyError::UnsafeContent(_)), "{err}");
    let held: Vec<_> = std::fs::read_dir(&outside).unwrap().map(|e| std::fs::read(e.unwrap().path()).unwrap()).collect();
    assert_eq!(held, [b"ORIGINAL-A".to_vec()], "the original stays where it is");
    assert_eq!(f.t.read("horizon/lib/a.dll"), None);
}

/// A game file can be a link (a shared install): moved into the backup folder a relative one leads nowhere for a while.
#[cfg(unix)]
#[test]
fn an_original_that_is_a_link_is_put_back() {
    let f = fixture();
    let target = f.plan.files.iter().map(|p| p.dest.join_to(&f.t.root)).find(|p| p.is_file()).expect("the plan replaces an original");
    let real = target.with_file_name("the-real-file");
    std::fs::rename(&target, &real).unwrap();
    std::os::unix::fs::symlink("the-real-file", &target).unwrap();
    let before = std::fs::read(&target).unwrap();
    apply(&deployer(&f, None), &f).unwrap();
    assert!(!std::fs::symlink_metadata(&target).unwrap().is_symlink(), "the mod's file is in place");
    deployer(&f, None).reset_to_stock().unwrap();
    assert!(std::fs::symlink_metadata(&target).unwrap().is_symlink(), "the link is back");
    assert_eq!(std::fs::read(&target).unwrap(), before);
}

#[test]
fn an_edited_settings_file_leaves_the_stored_one_alone_and_is_kept_on_reset() {
    let f = fixture();
    let d = deployer(&f, None);
    apply(&d, &f).unwrap();
    let (rel, edit) = ("horizon/cfg/same.cfg", b"edited in the game folder");
    let src = f.plan.files.iter().find(|p| p.dest.as_str() == rel).unwrap().src.clone();
    std::fs::write(f.t.root.join(rel), edit).unwrap();
    assert_eq!(std::fs::read(src).unwrap(), b"B-CFG");
    let undone = d.reset_to_stock().unwrap();
    let kept = undone.kept.iter().find(|k| k.dest.as_str() == rel).expect("the edit is kept");
    assert_eq!(f.t.read(kept.moved_to.as_ref().unwrap().to_str().unwrap()).unwrap(), edit);
}

#[test]
fn a_changed_setting_stays_through_later_applies_until_it_is_undone_or_the_mod_is_installed_again() {
    let f = fixture();
    let d = deployer(&f, None);
    let rel = "horizon/cfg/same.cfg";
    let at = f.t.root.join(rel);
    let read = || std::fs::read(&at).unwrap();
    let pause = || std::thread::sleep(std::time::Duration::from_millis(15));
    apply(&d, &f).unwrap();
    pause();
    std::fs::write(&at, b"mine").unwrap();
    assert!(apply(&d, &f).unwrap().kept.is_empty(), "nothing to tell: the change is still in the game");
    assert_eq!(read(), b"mine");
    apply(&d, &f).unwrap();
    assert_eq!(read(), b"mine", "also when nothing changed since");
    d.reset_to_stock().unwrap();
    assert!(!at.exists());
    apply(&d, &f).unwrap();
    assert_eq!(read(), b"mine", "and after a reset");
    // changed back by hand
    pause();
    std::fs::write(&at, b"B-CFG").unwrap();
    apply(&d, &f).unwrap();
    assert_eq!(read(), b"B-CFG");
    // changed again and then deleted: the mod's own file returns
    pause();
    std::fs::write(&at, b"mine 2").unwrap();
    apply(&d, &f).unwrap();
    std::fs::remove_file(&at).unwrap();
    apply(&d, &f).unwrap();
    assert_eq!(read(), b"B-CFG");
    // the mod is installed again: its stored file is a new one
    pause();
    std::fs::write(&at, b"mine 3").unwrap();
    d.reset_to_stock().unwrap();
    pause();
    let src = f.plan.files.iter().find(|p| p.dest.as_str() == rel).unwrap().src.clone();
    std::fs::remove_file(&src).unwrap();
    std::fs::write(&src, b"B-CFG").unwrap();
    apply(&d, &f).unwrap();
    assert_eq!(read(), b"B-CFG");
}

/// The same after the data folder was moved, with the mods in the game or not.
#[test]
fn a_changed_setting_is_found_again_when_the_data_folder_was_moved() {
    let rel = "horizon/cfg/same.cfg";
    for mods_in in [false, true] {
        let f = fixture();
        let (at, base) = (f.t.root.join(rel), f.t.state.parent().unwrap().to_path_buf());
        apply(&deployer(&f, None), &f).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(15));
        std::fs::write(&at, b"mine").unwrap();
        if !mods_in {
            deployer(&f, None).reset_to_stock().unwrap();
        }
        let to = base.join("moved");
        std::fs::create_dir(&to).unwrap();
        for d in [&f.t.state, &f.t.staging] {
            std::fs::rename(d, to.join(d.file_name().unwrap())).unwrap();
        }
        let mut again = f.plan.clone();
        for p in &mut again.files {
            p.src = to.join(p.src.strip_prefix(&base).unwrap());
        }
        let d = Deployer::new(&f.t.root, &to.join("state"), Box::new(Probe(false)), Arc::new(FakeClock::new(9)));
        assert!(d.apply(&again, &Quiet, &CancelToken::new()).unwrap().kept.is_empty(), "mods in: {mods_in}");
        assert_eq!(std::fs::read(&at).unwrap(), b"mine", "mods in: {mods_in}");
    }
}

/// A change that an older version stored, under the whole path of the mod's file, is not lost with the update.
#[test]
fn a_changed_setting_stored_by_an_older_version_goes_back_in() {
    use sha2::Digest;
    let f = fixture();
    let rel = "horizon/cfg/same.cfg";
    let src = &f.plan.files.iter().find(|p| p.dest.as_str() == rel).unwrap().src;
    let time = std::fs::metadata(src).unwrap().modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
    let key = hex::encode(&sha2::Sha256::digest(format!("{}\0{rel}\0{time}", src.display()))[..12]);
    let old = f.t.state.join("edits").join(key);
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("same.cfg"), b"mine").unwrap();
    apply(&deployer(&f, None), &f).unwrap();
    assert_eq!(f.t.read(rel).unwrap(), b"mine");
}

/// Which directory the Ledger of a game folder is in depends on the other game folders, and that changes.
#[test]
fn a_changed_setting_of_a_second_game_folder_goes_back_in_when_the_first_one_is_stock_again() {
    let f = fixture();
    let rel = "horizon/cfg/same.cfg";
    let two = f.t.root.with_file_name("two");
    std::fs::create_dir(&two).unwrap();
    let second = || Deployer::new(&two, &f.t.state, Box::new(Probe(false)), Arc::new(FakeClock::new(3)));
    let play = || second().apply(&f.plan, &Quiet, &CancelToken::new()).unwrap();
    apply(&deployer(&f, None), &f).unwrap();
    play();
    std::thread::sleep(std::time::Duration::from_millis(15));
    std::fs::write(two.join(rel), b"mine").unwrap();
    second().reset_to_stock().unwrap();
    deployer(&f, None).reset_to_stock().unwrap();
    play();
    assert_eq!(std::fs::read(two.join(rel)).unwrap(), b"mine");
}

/// A mod that was installed again, the same version, and then started: a change made after that is one of its settings.
#[test]
fn a_setting_changed_after_a_repair_and_a_start_goes_back_in() {
    let f = fixture();
    let d = deployer(&f, None);
    let rel = "horizon/cfg/same.cfg";
    let at = f.t.root.join(rel);
    let pause = || std::thread::sleep(std::time::Duration::from_millis(15));
    apply(&d, &f).unwrap();
    pause();
    let src = &f.plan.files.iter().find(|p| p.dest.as_str() == rel).unwrap().src;
    std::fs::remove_file(src).unwrap();
    std::fs::write(src, b"B-CFG").unwrap();
    apply(&d, &f).unwrap();
    pause();
    std::fs::write(&at, b"mine").unwrap();
    apply(&d, &f).unwrap();
    assert_eq!(std::fs::read(&at).unwrap(), b"mine");
}

/// Whatever step fails, a changed setting is in the game folder or in the store afterwards.
#[test]
fn a_changed_setting_survives_a_failure_at_every_step() {
    let rel = "horizon/cfg/same.cfg";
    for (step, sticky) in (0..200).flat_map(|n| [(n, false), (n, true)]) {
        let f = fixture();
        apply(&deployer(&f, None), &f).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        std::fs::write(f.t.root.join(rel), b"mine").unwrap();
        let failed = apply(&deployer(&f, Some(FlakyFs::new(Some(step), sticky, false))), &f).is_err();
        apply(&deployer(&f, None), &f).unwrap();
        assert_eq!(std::fs::read(f.t.root.join(rel)).unwrap(), b"mine", "step {step}, sticky {sticky}");
        if !failed && sticky {
            assert!(step > 20, "the failures were injected");
            return;
        }
    }
    panic!("never got past the last step");
}

#[test]
fn an_original_that_is_gone_from_the_backup_folder_is_reported() {
    let f = fixture();
    let d = deployer(&f, None);
    let backed_up = apply(&d, &f).unwrap().backed_up;
    assert!(backed_up > 0);
    std::fs::remove_dir_all(f.t.root.join(".hz-backup")).unwrap();
    let undone = d.reset_to_stock().unwrap();
    assert_eq!(undone.lost.len(), backed_up);
    for l in &undone.lost {
        assert!(l.join_to(&f.t.root).is_file(), "the game still has a file there");
    }
    assert!(d.reset_to_stock().unwrap().lost.is_empty());
}

#[test]
fn an_unchanged_apply_touches_nothing_and_any_change_makes_it_run_again() {
    let f = fixture();
    let d = deployer(&f, None);
    let first = apply(&d, &f).unwrap();
    let counter = FlakyFs::new(None, false, false);
    let ops = std::sync::Arc::clone(&counter.ops);
    let counted = deployer(&f, Some(counter));
    assert_eq!(apply(&counted, &f).unwrap(), first);
    assert_eq!(ops.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert!(d.verify(true).unwrap().is_empty());
    let file = f.plan.files[0].dest.join_to(&f.t.root);
    std::fs::remove_file(&file).unwrap();
    apply(&counted, &f).unwrap();
    assert!(file.is_file() && ops.load(std::sync::atomic::Ordering::SeqCst) > 0);
    // a stored file with new content is placed again
    std::thread::sleep(std::time::Duration::from_millis(15));
    let p = f.plan.files.iter().find(|p| p.dest.as_str() == "horizon/cfg/same.cfg").unwrap();
    std::fs::write(&p.src, b"NEW").unwrap();
    apply(&d, &f).unwrap();
    assert_eq!(std::fs::read(p.dest.join_to(&f.t.root)).unwrap(), b"NEW");
}

/// The game on a drive that stores the time of a file only roughly and has no links: exFAT, FAT, many network drives.
#[test]
fn coarse_file_times_cost_neither_a_changed_setting_nor_a_new_apply_at_each_launch() {
    for step in [10, 1000, 2000] {
        let f = fixture();
        for p in &f.plan.files {
            set_time(&p.src, 1_790_000_001_234).unwrap();
        }
        let mut disk = FlakyFs::new(None, false, true);
        disk.time_step = step;
        let ops = disk.ops.clone();
        let d = deployer(&f, Some(disk));
        apply(&d, &f).unwrap();
        let first = ops.load(Ordering::SeqCst);
        apply(&d, &f).unwrap();
        assert_eq!(ops.load(Ordering::SeqCst), first, "{step} ms: nothing changed, so nothing is placed again");
        let rel = "horizon/cfg/same.cfg";
        std::fs::write(f.t.root.join(rel), b"mine").unwrap();
        for _ in 0..2 {
            assert!(apply(&d, &f).unwrap().kept.is_empty(), "{step} ms");
            assert_eq!(f.t.read(rel).unwrap(), b"mine", "{step} ms");
            d.reset_to_stock().unwrap();
        }
        // the mod is installed again: its own settings come back
        let src = &f.plan.files.iter().find(|p| p.dest.as_str() == rel).unwrap().src;
        set_time(src, 1_790_000_009_000).unwrap();
        apply(&d, &f).unwrap();
        assert_eq!(f.t.read(rel).unwrap(), b"B-CFG", "{step} ms");
    }
}

#[test]
fn a_changed_setting_stays_when_the_mod_folder_is_spelled_with_a_capital() {
    let mut f = fixture();
    for p in &mut f.plan.files {
        if let Some(rest) = p.dest.as_str().strip_prefix("horizon/") {
            p.dest = SafePath::parse(&format!("Horizon/{rest}")).unwrap();
        }
    }
    let d = deployer(&f, None);
    apply(&d, &f).unwrap();
    let at = f.t.root.join("Horizon/cfg/same.cfg");
    std::thread::sleep(std::time::Duration::from_millis(15));
    std::fs::write(&at, b"mine").unwrap();
    apply(&d, &f).unwrap();
    assert_eq!(std::fs::read(&at).unwrap(), b"mine");
    d.reset_to_stock().unwrap();
    assert!(!at.exists());
}
