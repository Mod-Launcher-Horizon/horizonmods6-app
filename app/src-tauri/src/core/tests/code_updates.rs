//! Updates that wait for the player's word, and code under another file name.
use super::super::dto::UpdatePolicy;
use super::*;

fn put(e: &Env, ident: &str, rev: &str, pack: &std::path::Path) {
    ticket_for(e, ident, rev, pack);
    e.b.catalog_install(ident, Some(rev)).unwrap();
    wait_until("install", || e.b.transfers_list().iter().all(|t| t.state == TransferState::Done));
}

#[test]
fn code_is_known_by_name_on_linux_too() {
    for name in ["a.so", "x/liba.so.1", "liba.SO.1.2", "a.sh", "a.run", "A.AppImage", "a.desktop", "a.dll", "a.msi", "a.js", "a.HTA", "a.lnk", "a.py"] {
        assert!(super::super::index::is_native_code(name), "{name}");
    }
    for name in ["a.so.txt", "a.so.", "a.so.1.", "also", "a.sofa", "a.png", "a.json", "apy"] {
        assert!(!super::super::index::is_native_code(name), "{name}");
    }
}

#[test]
fn an_update_with_the_first_code_and_a_pinned_mod_wait_for_a_yes() {
    let e = Env::new();
    if cfg!(windows) {
        // any program with a version stands in for a game whose build is known; elsewhere builds cannot be read
        std::fs::copy(PathBuf::from(std::env::var("SystemRoot").unwrap()).join("System32/where.exe"), e.game.join("Game.exe")).unwrap();
        e.b.rescan().unwrap();
    }
    let plain = |ident: &str, rev: &str| PackFolder::new(ident, rev).file("f", rev.as_bytes()).place("f", Some("game:/horizon/f"));
    let one = e.pack(plain("ann/one", "1.0.0"), "one1.hzpack");
    let two = e.pack(plain("ann/one", "2.0.0").file("p.dll", b"MZ").place("p.dll", Some("game:/horizon/p.dll")).plugin("p.dll"), "one2.hzpack");
    let three = e.pack(plain("ann/one", "3.0.0").file("p.dll", b"MZ3").place("p.dll", Some("game:/horizon/p.dll")).plugin("p.dll"), "one3.hzpack");
    let mut releases = vec![release(&e, "1.0.0", &one), release(&e, "2.0.0", &two)];
    let build = e.b.game_status().installs[0].build.clone().unwrap_or_else(|| "1.0".into());
    releases.iter_mut().for_each(|r| r["builds"] = json!([build]));
    serve_index(&e, 1, json!([{"ident": "ann/one", "releases": releases}]), LIVE);
    e.b.index_refresh().unwrap();
    put(&e, "ann/one", "1.0.0", &one);
    e.b.updates_set_policy("ann/one", UpdatePolicy::Auto).unwrap();

    let held = e.b.updates_held().unwrap();
    assert_eq!((held.len(), held[0].to.as_str(), held[0].adds_code, held[0].pinned_rev.clone()), (1, "2.0.0", true, None));
    let report = e.b.updates_check().unwrap();
    assert_eq!(report.mods[0].policy, UpdatePolicy::Notify, "not done automatically");
    assert_eq!(report.mods[0].compatible, cfg!(windows));
    if cfg!(windows) {
        assert!(e.b.updates_apply_mod("ann/one").unwrap_err().message.contains("for the first time"));
    }

    // with code already there, the next one is an ordinary update again, until the mod is pinned
    put(&e, "ann/one", "2.0.0", &two);
    assert!(e.b.library_list().unwrap()[0].native_code);
    let mut next = release(&e, "3.0.0", &three);
    next["builds"] = json!([build]);
    releases.push(next);
    serve_index(&e, 2, json!([{"ident": "ann/one", "releases": releases}]), LIVE);
    e.b.index_refresh().unwrap();
    assert!(e.b.updates_held().unwrap().is_empty());
    assert_eq!(e.b.updates_check().unwrap().mods[0].policy, UpdatePolicy::Auto);
    e.b.library_pin_version("ann/one", Some("1.0.0")).unwrap();
    let held = e.b.updates_held().unwrap();
    assert_eq!((held[0].adds_code, held[0].pinned_rev.as_deref()), (false, Some("1.0.0")));
    if !cfg!(windows) {
        return;
    }
    assert!(e.b.updates_apply_mod("ann/one").unwrap_err().message.contains("pinned it to 1.0.0"));
    ticket_for(&e, "ann/one", "3.0.0", &three);
    e.b.updates_apply_held("ann/one").unwrap();
    wait_until("install", || e.b.transfers_list().iter().all(|t| t.state == TransferState::Done));
    let m = e.b.library_list().unwrap().remove(0);
    assert_eq!((m.rev.as_str(), m.pinned_rev), ("3.0.0", None));
}

/// Unpinned before the new version is here, the mod would run as the newest one already installed: neither what was pinned
/// nor what was asked for.
#[test]
fn an_update_that_does_not_arrive_leaves_the_pin() {
    if !cfg!(windows) {
        return; // without a build to compare, updates are refused
    }
    let e = Env::new();
    std::fs::copy(PathBuf::from(std::env::var("SystemRoot").unwrap()).join("System32/where.exe"), e.game.join("Game.exe")).unwrap();
    e.b.rescan().unwrap();
    let build = e.b.game_status().installs[0].build.clone().unwrap();
    let plain = |rev: &str| PackFolder::new("ann/one", rev).file("f", rev.as_bytes()).place("f", Some("game:/horizon/f"));
    let packs: Vec<_> = ["1.0.0", "2.0.0", "3.0.0"].iter().map(|v| (*v, e.pack(plain(v), &format!("{v}.hzpack")))).collect();
    let releases: Vec<Value> = packs.iter().map(|(v, p)| { let mut r = release(&e, v, p); r["builds"] = json!([build]); r }).collect();
    serve_index(&e, 1, json!([{"ident": "ann/one", "releases": releases}]), LIVE);
    e.b.index_refresh().unwrap();
    for (v, p) in &packs[..2] {
        put(&e, "ann/one", v, p);
    }
    e.b.library_pin_version("ann/one", Some("1.0.0")).unwrap();
    let in_use = || { let m = e.b.library_list().unwrap().remove(0); (m.rev, m.pinned_rev) };
    let ended = |want: TransferState| wait_until("the download", || e.b.transfers_list().last().is_some_and(|t| t.rev == "3.0.0" && t.state == want));

    ticket_for(&e, "ann/one", "3.0.0", &packs[2].1);
    let served = std::mem::take(&mut *lock(&e.http.0));
    e.b.updates_apply_held("ann/one").unwrap();
    ended(TransferState::Failed);
    assert_eq!(in_use(), ("1.0.0".into(), Some("1.0.0".into())));

    // "Try again", with another loadout in use by then: the one it was asked for in is unpinned
    let (first, other) = (e.b.loadouts_list().unwrap()[0].id.clone(), e.b.loadouts_create("Other").unwrap().id);
    e.b.loadouts_activate(&other).unwrap();
    e.b.library_pin_version("ann/one", Some("2.0.0")).unwrap();
    e.b.loadouts_activate(&first).unwrap();
    e.b.library_pin_version("ann/one", Some("1.0.0")).unwrap();
    *lock(&e.http.0) = served;
    e.b.updates_apply_held("ann/one").unwrap();
    ended(TransferState::Done);
    assert_eq!(in_use(), ("3.0.0".into(), None));
    e.b.loadouts_activate(&other).unwrap();
    assert_eq!(in_use(), ("2.0.0".into(), Some("2.0.0".into())));
}

#[test]
fn a_program_under_another_name_counts_as_code() {
    let e = Env::new();
    let p = PackFolder::new("ann/ld", "1.0.0").file("data.bin", b"MZ\x90\0program").place("data.bin", Some("game:/horizon/loader.exe")).loader("data.bin", &[]);
    let m = e.b.library_install_from_file(e.pack(p, "ld.hzpack").to_str().unwrap()).unwrap();
    assert!(m.native_code && m.starts_game);
    assert_eq!(m.starts_with.as_deref(), Some("data.bin"));
    let p = PackFolder::new("ann/tex", "1.0.0").file("data.bin", b"just data").place("data.bin", Some("game:/horizon/data.bin"));
    assert!(!e.b.library_install_from_file(e.pack(p, "tex.hzpack").to_str().unwrap()).unwrap().native_code);
}
