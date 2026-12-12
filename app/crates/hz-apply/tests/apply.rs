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

    assert_eq!(d.reset_to_stock().unwrap(), 4);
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
    assert_eq!(apply(&deployer(&f, None), &f).unwrap().linked, 3);
}

#[test]
fn reset_works_from_the_ledger_alone() {
    let f = fixture();
    let d = deployer(&f, None);
    apply(&d, &f).unwrap();
    std::fs::remove_dir_all(&f.t.staging).unwrap();
    let n = reset_to_stock(&f.t.state, &Probe(false), &RealFs, &FakeClock::new(5)).unwrap();
    assert_eq!(n, 4);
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
