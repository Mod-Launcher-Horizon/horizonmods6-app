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
fn a_pack_from_a_newer_horizonmods_says_to_update_horizonmods() {
    let e = Env::new();
    let plain = PackFolder::new("ann/one", "1.0.0").file("f", b"1").place("f", Some("game:/horizon/f"));
    let pack = |change: &dyn Fn(&mut Value)| {
        let mut manifest = plain.manifest();
        change(&mut manifest);
        let path = e.scratch.path().join("new.hzpack");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        for (name, body) in [("pack.json", manifest.to_string()), ("f", "1".to_owned())] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut zip, body.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        path
    };
    let from_file = |p: &PathBuf| crate::error::user_message(&e.b.library_install_from_file(p.to_str().unwrap()).unwrap_err());
    let (field, format) = (pack(&|m| m["fromTheFuture"] = json!(true)), "schema must be 2");
    let said = from_file(&field);
    assert!(said.contains("Update HorizonMods") && said.contains("fromTheFuture") && said.contains("creator"), "{said}");
    let said = from_file(&pack(&|m| m["schema"] = json!(3)));
    assert!(said.contains("Update HorizonMods") && said.contains(format), "{said}");
    // a mistake is a mistake, whatever the version
    let said = from_file(&pack(&|m| m["title"] = json!("")));
    assert!(said.contains("has problems") && !said.contains("Update HorizonMods"), "{said}");

    // the server took this one, so it is the launcher that is behind
    let field = pack(&|m| m["fromTheFuture"] = json!(true));
    ticket_for(&e, "ann/one", "1.0.0", &field);
    reviewed(&e, "ann/one", "1.0.0", &field);
    e.b.catalog_install("ann/one", Some("1.0.0")).unwrap();
    wait_until("the refusal", || e.b.transfers_list()[0].state == TransferState::Failed);
    let said = e.b.transfers_list()[0].error.clone().unwrap();
    assert!(said.starts_with("This mod needs a newer version of HorizonMods. Update HorizonMods") && !said.contains("creator"), "{said}");
}

#[cfg(windows)]
#[test]
fn a_version_that_differs_only_in_capitals_takes_the_place_of_the_other() {
    let e = Env::new();
    let pack = |rev: &str, content: &str| e.pack(PackFolder::new("ann/one", rev).file("f", content.as_bytes()).place("f", Some("game:/horizon/f")), &format!("{content}.hzpack"));
    let (one, three) = (pack("1.0.0-RC.1", "one"), pack("1.0.0-rc.1", "three"));
    serve_index(&e, 1, json!([{"ident": "ann/one", "releases": [release(&e, "1.0.0-RC.1", &one), release(&e, "1.0.0-rc.1", &three)]}]), LIVE);
    e.b.index_refresh().unwrap();
    for (rev, content, p) in [("1.0.0-RC.1", "one", &one), ("1.0.0-rc.1", "three", &three)] {
        put(&e, "ann/one", rev, p);
        let all = e.b.vault().installed().unwrap();
        assert_eq!(all.iter().map(|m| m.rev.as_str()).collect::<Vec<_>>(), [rev], "its files are the only ones there");
        assert_eq!(std::fs::read_to_string(e.b.staged_dir("ann/one", rev).join("f")).unwrap(), content);
    }
}

/// A pack made for a newer launcher, say. Only Windows: elsewhere the game build is not known, and nothing is updated by itself.
#[cfg(windows)]
#[test]
fn an_automatic_update_this_launcher_cannot_read_is_downloaded_once() {
    let e = Env::new();
    std::fs::copy(PathBuf::from(std::env::var("SystemRoot").unwrap()).join("System32/where.exe"), e.game.join("Game.exe")).unwrap();
    e.b.rescan().unwrap();
    let build = e.b.game_status().installs[0].build.clone().unwrap();
    let plain = |rev: &str| PackFolder::new("ann/one", rev).file("f", rev.as_bytes()).place("f", Some("game:/horizon/f"));
    let one = e.pack(plain("1.0.0"), "one1.hzpack");
    let newer = |rev: &str| {
        let mut manifest = plain(rev).manifest();
        manifest["fromTheFuture"] = json!(true);
        let path = e.scratch.path().join(format!("{rev}.hzpack"));
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        for (name, body) in [("pack.json", manifest.to_string()), ("f", rev.to_owned())] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut zip, body.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        path
    };
    let (two, three) = (newer("2.0.0"), newer("3.0.0"));
    let offer = |seq, packs: &[(&str, &PathBuf)]| {
        let releases: Vec<Value> = packs.iter().map(|(rev, p)| { let mut r = release(&e, rev, p); r["builds"] = json!([build]); r }).collect();
        serve_index(&e, seq, json!([{"ident": "ann/one", "releases": releases}]), LIVE);
        e.b.index_refresh().unwrap();
    };
    offer(1, &[("1.0.0", &one), ("2.0.0", &two)]);
    put(&e, "ann/one", "1.0.0", &one);
    e.b.updates_set_policy("ann/one", UpdatePolicy::Auto).unwrap();
    e.api.on("mods/ann/one", Ok(json!({"versions": []}).to_string()));
    ticket_for(&e, "ann/one", "2.0.0", &two);
    ticket_for(&e, "ann/one", "3.0.0", &three);
    let settle = || wait_until("the download", || e.b.transfers_list().iter().all(|t| matches!(t.state, TransferState::Done | TransferState::Failed)));
    let hours = |n: usize| {
        lock(&e.api.seen).clear();
        for _ in 0..n {
            e.clock.advance(3601);
            e.b.auto_update_if_due();
            settle();
        }
        assert!(e.b.is_online(), "or nothing would be asked for");
        lock(&e.api.seen).iter().filter(|s| s.ends_with("/download")).count()
    };
    assert_eq!(hours(5), 1, "not again every hour");
    // by hand it is still tried, and a later version is a new try
    lock(&e.api.seen).clear();
    e.b.updates_apply_mod("ann/one").unwrap();
    settle();
    assert_eq!(lock(&e.api.seen).iter().filter(|s| s.ends_with("/download")).count(), 1);
    offer(2, &[("1.0.0", &one), ("2.0.0", &two), ("3.0.0", &three)]);
    assert_eq!(hours(3), 1);
    // and so is the same version once HorizonMods itself is another one
    e.b.set_kv_json(&super::super::updates::refused_key("ann/one"), &("3.0.0", "another")).unwrap();
    assert_eq!(hours(3), 1);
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
