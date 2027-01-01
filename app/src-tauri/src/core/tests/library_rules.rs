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
fn a_loadout_name_nobody_can_see_is_no_name() {
    let e = Env::new();
    let first = e.b.loadouts_list().unwrap()[0].id.clone();
    for name in ["\u{200b}", " \u{2800} ", "\u{3164}", "\u{ad}\u{2060}", "\u{fe0f}", "\u{202e}\n"] {
        assert!(e.b.loadouts_create(name).is_err(), "{name:?}");
        assert!(e.b.loadouts_rename(&first, name).is_err(), "{name:?}");
    }
    assert_eq!(e.b.loadouts_list().unwrap().len(), 1);
    e.b.loadouts_create("Weekend").unwrap();
    assert!(e.b.loadouts_create("Weekend\u{200b}").is_err(), "it would look the same as the other one");
    assert_eq!(e.b.loadouts_rename(&first, "a\u{202e}b\nc").unwrap().name, "abc");
    // one from a shared set gets a name instead
    assert_eq!(e.b.loadouts_from("\u{200b}", &["ann/one".into()]).unwrap().name, "Shared loadout");
    // and what belongs to emoji and letters stays
    for name in ["👨\u{200d}👩\u{200d}👧", "❤\u{fe0f}", "🏴\u{e0067}\u{e0062}\u{e0073}\u{e0063}\u{e0074}\u{e007f}", "می\u{200c}خواهم"] {
        assert_eq!(e.b.loadouts_create(name).unwrap().name, name);
    }
}

/// A loadout file comes from anywhere: cut off, changed by hand, or saved by another editor.
#[test]
fn a_loadout_file_that_is_damaged_or_odd_is_answered_in_plain_words() {
    let e = Env::new();
    let f = e.scratch.path().join("x.hzloadout");
    let import = |text: &str| {
        std::fs::write(&f, text).unwrap();
        e.b.loadouts_import(f.to_str().unwrap()).map(|l| l.name).map_err(|e| e.message)
    };
    let of = |version: u32, name: &str, entries: Value| json!({"format": "hz-loadout", "version": version, "name": name, "entries": entries}).to_string();
    let one = json!({"ident": "ann/one", "enabled": true, "pinned_rev": null, "tunables": {}});
    for text in ["[1]", "\"x\"", "7", "{}", "{\"format\":\"other\",\"version\":1}"] {
        assert_eq!(import(text).unwrap_err(), "That is not a loadout file.", "{text}");
    }
    assert!(import(&of(2, "A", json!([]))).unwrap_err().contains("newer HorizonMods"));
    for text in [of(1, "A", json!([one, one])), of(1, "A", json!([{"ident": "ann/one"}])), json!({"format": "hz-loadout", "version": 1, "name": "A"}).to_string()] {
        assert_eq!(import(&text).unwrap_err(), "That loadout file is damaged, so nothing was imported.", "{text}");
    }
    assert_eq!(e.b.loadouts_list().unwrap().len(), 1, "nothing is left of them");
    assert_eq!(import(&format!("\u{feff}{}", of(1, "Saved by an editor", json!([one])))).unwrap(), "Saved by an editor");
    assert_eq!(import(&of(1, "a\u{202e}b\n\u{0}c", json!([]))).unwrap(), "abc");
    assert_eq!(import(&of(1, "\u{202e}\n", json!([]))).unwrap(), "Imported loadout");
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
