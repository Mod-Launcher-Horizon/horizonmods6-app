//! Mods that need or exclude each other, options, and packs with the game's older name.
use super::*;

fn pack(ident: &str, rev: &str) -> PackFolder {
    let name = format!("{}.cfg", ident.replace('/', "_"));
    PackFolder::new(ident, rev).file(&name, ident.as_bytes()).place(&name, Some(&format!("game:/horizon/{name}")))
}

fn add(e: &Env, p: PackFolder, name: &str) {
    e.b.library_install_from_file(e.pack(p, name).to_str().unwrap()).unwrap();
}

#[test]
fn mods_that_need_each_other_can_be_switched_off_and_removed() {
    let e = Env::new();
    add(&e, pack("ann/one", "1.0.0").needs("bob/two", "*"), "one.hzpack");
    add(&e, pack("bob/two", "1.0.0").needs("ann/one", "*"), "two.hzpack");
    add(&e, pack("cat/three", "1.0.0").needs("bob/two", "*"), "three.hzpack");
    for i in ["ann/one", "bob/two", "cat/three"] {
        e.b.library_set_enabled(i, true).unwrap();
    }
    assert!(e.b.sequence_auto_sort().is_err() && e.b.sequence_get().unwrap().clashes.iter().any(|c| c.kind == "cycle"));
    let err = e.b.library_set_enabled("bob/two", false).unwrap_err().message;
    assert_eq!(err, "cat/three needs bob/two. Switch that mod off first, then switch off bob/two.", "outside the loop it still counts");
    e.b.library_set_enabled("cat/three", false).unwrap();
    e.b.library_set_enabled("bob/two", false).unwrap();
    e.b.library_set_enabled("ann/one", false).unwrap();

    // off, they are in nobody's way
    e.mod_on("dan/lib", "1.0.0", "lib.cfg");
    assert!(e.b.sequence_get().unwrap().clashes.is_empty());
    e.b.sequence_auto_sort().unwrap();
    e.b.library_uninstall("ann/one").unwrap();
}

#[test]
fn a_damaged_mod_does_not_lift_the_guard_of_the_others() {
    let e = Env::new();
    add(&e, pack("ann/lib", "1.0.0"), "lib.hzpack");
    add(&e, pack("bob/two", "1.0.0").needs("ann/lib", "*"), "two.hzpack");
    add(&e, pack("cat/three", "1.0.0"), "three.hzpack");
    for i in ["ann/lib", "bob/two", "cat/three"] {
        e.b.library_set_enabled(i, true).unwrap();
    }
    std::fs::remove_dir_all(e.root.join("staging/cat__three@1.0.0")).unwrap();
    for r in [e.b.library_set_enabled("ann/lib", false), e.b.library_uninstall("ann/lib")] {
        assert!(r.unwrap_err().message.starts_with("bob/two needs ann/lib."));
    }
    e.b.library_uninstall("cat/three").unwrap();
}

/// Quick clicks arrive side by side, and each one reads the loadout, changes it and stores it.
#[test]
fn switches_at_the_same_moment_all_count() {
    let e = Env::new();
    let idents: Vec<String> = (0..12).map(|i| format!("ann/m{i}x")).collect();
    for i in &idents {
        add(&e, pack(i, "1.0.0"), "one.hzpack");
    }
    let mut order = idents.clone();
    order.reverse();
    for on in [true, false, true] {
        std::thread::scope(|s| {
            for i in &idents {
                s.spawn(|| e.b.library_set_enabled(i, on).unwrap());
            }
            s.spawn(|| e.b.sequence_set(&order, &[]).unwrap());
        });
        let now = e.b.library_list().unwrap();
        assert!(now.iter().all(|m| m.enabled == on), "{:?}", now.iter().map(|m| (&m.ident, m.enabled)).collect::<Vec<_>>());
        order.reverse();
    }
}

#[test]
fn nothing_is_uninstalled_while_a_launch_is_prepared() {
    let e = Env::new();
    add(&e, pack("ann/one", "1.0.0"), "one.hzpack");
    for phase in [LaunchPhase::Applying, LaunchPhase::Verifying, LaunchPhase::Starting] {
        e.b.set_launch(super::super::dto::LaunchState { phase, mode: Some(LaunchMode::Modded), message: String::new(), suspect: None });
        assert!(e.b.library_uninstall("ann/one").unwrap_err().message.contains("The game is starting"));
    }
    e.b.set_launch(super::super::dto::LaunchState { phase: LaunchPhase::Idle, mode: None, message: String::new(), suspect: None });
    e.b.library_uninstall("ann/one").unwrap();
}

#[test]
fn a_declared_clash_is_refused_at_the_switch_and_named_in_the_preview() {
    let e = Env::new();
    add(&e, pack("ann/one", "1.0.0").field("clashes", json!(["bob/two"])).field("title", json!("One")), "one.hzpack");
    add(&e, pack("bob/two", "1.0.0").field("title", json!("Two")), "two.hzpack");
    for (first, second) in [("ann/one", "bob/two"), ("bob/two", "ann/one")] {
        e.b.library_set_enabled(first, true).unwrap();
        let err = e.b.library_set_enabled(second, true).unwrap_err().message;
        assert!(err.contains("do not work together, says One"), "{err}");
        e.b.library_set_enabled(first, false).unwrap();
    }
    // a loadout from before can still hold both
    e.b.edit_entries(|entries, _| { entries.iter_mut().for_each(|x| x.enabled = true); Ok(()) }).unwrap();
    assert!(e.b.apply_preview(LaunchMode::Modded).unwrap().warnings.iter().any(|w| w.contains("does not work together with Two")));
}

#[test]
fn options_reach_the_game_folder_and_leave_it_again() {
    let e = Env::new();
    let options = json!([
        {"key": "haze", "label": "Haze", "kind": "number", "min": 0, "max": 1, "default": 0.5},
        {"key": "rain", "label": "Rain", "kind": "toggle", "default": false},
        {"key": "tone", "label": "Tone", "kind": "choice", "choices": ["warm", "cold"], "default": "warm"}]);
    add(&e, pack("ann/sky", "1.0.0").field("tunables", options), "sky.hzpack");
    e.b.library_set_enabled("ann/sky", true).unwrap();
    assert_eq!(e.b.library_list().unwrap()[0].tunables[2].choices, ["warm", "cold"]);
    let file = e.game.join("horizon/options/ann__sky.json");
    let launched = || {
        e.b.launch(LaunchMode::Modded).unwrap();
        wait_idle(&e.b);
        serde_json::from_slice::<Value>(&std::fs::read(&file).unwrap()).unwrap()
    };
    assert_eq!(launched(), json!({"schema": 1, "mod": "ann/sky", "rev": "1.0.0", "options": {"haze": 0.5, "rain": false, "tone": "warm"}}));
    e.b.library_set_tunable("ann/sky", "haze", json!(0.87)).unwrap();
    e.b.library_set_tunable("ann/sky", "tone", json!("cold")).unwrap();
    assert_eq!(launched()["options"], json!({"haze": 0.87, "rain": false, "tone": "cold"}));
    e.b.launch(LaunchMode::Stock).unwrap();
    wait_idle(&e.b);
    assert!(!file.exists());
}

#[test]
fn options_from_a_shared_loadout_are_checked_and_what_the_pack_does_not_allow_is_dropped() {
    let e = Env::new();
    let options = json!([
        {"key": "haze", "label": "Haze", "kind": "number", "min": 0, "max": 1, "default": 0.5},
        {"key": "rain", "label": "Rain", "kind": "toggle", "default": false},
        {"key": "tone", "label": "Tone", "kind": "choice", "choices": ["warm", "cold"], "default": "warm"}]);
    add(&e, pack("ann/sky", "1.0.0").field("tunables", options), "sky.hzpack");
    let shared = json!({"format": "hz-loadout", "version": 1, "name": "Shared", "entries": [
        {"ident": "ann/sky", "enabled": true, "pinned_rev": null, "tunables": {"haze": 7, "rain": "yes", "tone": "cold", "evil": "x".repeat(5000)}},
        {"ident": "bob/gone", "enabled": false, "pinned_rev": null, "tunables": {"anything": [1, 2, 3]}}]});
    let path = e.scratch.path().join("shared.hzloadout");
    std::fs::write(&path, shared.to_string()).unwrap();
    let l = e.b.loadouts_import(path.to_str().unwrap()).unwrap();
    let id: i64 = l.id.parse().unwrap();
    let kept: Vec<Value> = e.b.vault().entries(id).unwrap().into_iter().map(|x| x.tunables).collect();
    assert_eq!(kept, [json!({"tone": "cold"}), json!({})], "only what the installed pack allows is stored");

    // and a value that got into the database some other way is never written for the mod
    e.b.loadouts_activate(&l.id).unwrap();
    let mut entries = e.b.vault().entries(id).unwrap();
    entries[0].tunables = json!({"haze": 99, "tone": "cold"});
    e.b.vault().set_entries(id, &entries).unwrap();
    e.b.launch(LaunchMode::Modded).unwrap();
    wait_idle(&e.b);
    let written: Value = serde_json::from_slice(&std::fs::read(e.game.join("horizon/options/ann__sky.json")).unwrap()).unwrap();
    assert_eq!(written["options"], json!({"haze": 0.5, "rain": false, "tone": "cold"}));
}

#[test]
fn an_installed_pack_with_another_game_name_still_works_but_a_new_file_needs_the_current_one() {
    let e = Env::new();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    let json_file = e.b.staged_dir("ann/one", "1.0.0").join("pack.json");
    let mut old: Value = serde_json::from_slice(&std::fs::read(&json_file).unwrap()).unwrap();
    old["target"]["game"] = json!("former-name");
    std::fs::write(&json_file, old.to_string()).unwrap();
    let m = e.b.library_list().unwrap().remove(0);
    assert!(!m.damaged && m.title == "Test pack");

    let file = e.pack(pack("ann/two", "1.0.0").field("target", json!({"game": "former-name", "builds": ["1.0"]})), "two.hzpack");
    let err = e.b.library_install_from_file(file.to_str().unwrap()).unwrap_err().message;
    assert!(err.contains("target.game: game must be horizon"), "{err}");
    let file = e.pack(pack("ann/two", "1.0.0").field("requires", json!({"gpu": ["intel"]})), "gpu.hzpack");
    let err = e.b.library_install_from_file(file.to_str().unwrap()).unwrap_err().message;
    assert!(err.contains("requires.gpu") && err.contains("nvidia"), "{err}");
}

#[test]
fn a_new_loadout_does_not_inherit_the_locks_of_a_deleted_one() {
    let e = Env::new();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    let first = e.b.loadouts_list().unwrap()[0].id.clone();
    let gone = e.b.loadouts_create("Gone").unwrap();
    e.b.loadouts_activate(&gone.id).unwrap();
    e.b.sequence_set(&["ann/one".into()], &["ann/one".into()]).unwrap();
    e.b.loadouts_activate(&first).unwrap();
    e.b.loadouts_remove(&gone.id).unwrap();
    let new = e.b.loadouts_create("New").unwrap();
    assert_eq!(new.id, gone.id, "the database gives the number out again");
    e.b.loadouts_activate(&new.id).unwrap();
    assert!(e.b.sequence_get().unwrap().locked.is_empty());
    // a copy keeps what was locked in the original
    e.b.sequence_set(&["ann/one".into()], &["ann/one".into()]).unwrap();
    let copy = e.b.loadouts_duplicate(&new.id).unwrap();
    e.b.loadouts_activate(&copy.id).unwrap();
    assert_eq!(e.b.sequence_get().unwrap().locked, ["ann/one"]);
}

#[test]
fn a_shared_loadout_keeps_its_missing_mods_until_they_are_installed() {
    let e = Env::new();
    e.mod_on("ann/one", "1.0.0", "a.cfg");
    e.mod_on("ann/four", "1.0.0", "d.cfg");
    let own = e.b.loadouts_list().unwrap()[0].id.clone();
    let l = e.b.loadouts_from("From a friend", &["ann/one", "bob/two", "bob/three", "ann/four"].map(str::to_owned)).unwrap();
    assert_eq!(l.missing, ["bob/two", "bob/three"]);

    e.b.loadouts_activate(&l.id).unwrap();
    let listed = || e.b.loadouts_list().unwrap().into_iter().find(|x| x.id == l.id).unwrap().missing;
    assert_eq!(listed(), ["bob/two", "bob/three"], "switching to it does not drop them");
    e.b.library_set_enabled("ann/one", false).unwrap();
    e.b.sequence_set(&["ann/four".into(), "ann/one".into()], &[]).unwrap();
    assert_eq!(listed(), ["bob/two", "bob/three"], "nor does a change in the Garage");
    assert_eq!(e.b.enabled_plan_mods().unwrap().len(), 1, "a launch goes on without them");

    let p = PackFolder::new("bob/two", "1.0.0").file("f.bin", b"two").place("f.bin", Some("game:/horizon/b.cfg"));
    e.b.library_install_from_file(e.pack(p, "two.hzpack").to_str().unwrap()).unwrap();
    assert!(e.b.library_list().unwrap().iter().any(|m| m.ident == "bob/two" && m.enabled), "installed: now it is on");
    assert_eq!(e.b.sequence_get().unwrap().order, ["ann/four", "ann/one", "bob/two"], "where the friend had it: behind ann/one");
    assert_eq!(listed(), ["bob/three"]);

    // uninstalled by the person: gone from every loadout
    e.b.library_uninstall("bob/two").unwrap();
    assert_eq!(listed(), ["bob/three"]);
    e.b.loadouts_activate(&own).unwrap();
    assert_eq!(e.b.loadouts_list().unwrap().iter().flat_map(|x| x.missing.clone()).collect::<Vec<_>>(), ["bob/three"]);
}
