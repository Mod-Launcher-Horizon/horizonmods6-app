//! What players are told when the signed index changes.
use super::*;

fn events(e: &Env) -> usize {
    lock(&e.rec.0).iter().filter(|(n, _)| n == "library").count()
}

fn bodies(e: &Env, kind: &str) -> Vec<String> {
    e.b.vault().notices(true).unwrap().into_iter().filter(|n| n.kind == kind).map(|n| n.body).collect()
}

fn installed(e: &Env, ident: &str, rev: &str) -> Value {
    let pack = e.pack(PackFolder::new(ident, rev).file("f.bin", ident.as_bytes()).place("f.bin", Some(&format!("game:/horizon/{}.cfg", ident.replace('/', "-")))), &format!("{}-{rev}.hzpack", ident.replace('/', "_")));
    e.b.library_install_from_file(pack.to_str().unwrap()).unwrap();
    release(e, rev, &pack)
}

#[test]
fn the_garage_is_told_when_a_new_index_changes_a_mod_that_is_off() {
    let e = Env::new();
    let mut rel = installed(&e, "ann/one", "1.0.0");
    let serve = |seq, rel: &Value| {
        serve_index(&e, seq, json!([{"ident": "ann/one", "releases": [rel]}]), LIVE);
        e.b.index_refresh().unwrap();
    };
    serve(1, &rel);
    let first = events(&e);
    serve(1, &rel);
    assert_eq!(events(&e), first, "the same index again is no news");
    rel["revoked"] = json!({"at": "2027-01-14T00:00:00Z", "reason": "other"});
    serve(2, &rel);
    assert_eq!(events(&e), first + 1);
    assert!(bodies(&e, "revoked").is_empty(), "it was off already");

    let m = &e.b.library_list().unwrap()[0];
    assert_eq!((m.revoked.as_deref(), m.revoked_revs.clone()), (Some("other"), vec!["1.0.0".to_owned()]));
    for err in [e.b.library_set_enabled("ann/one", true).unwrap_err(), e.b.library_pin_version("ann/one", Some("1.0.0")).unwrap_err()] {
        assert!(err.message.contains("was revoked by HorizonMods moderators") && !err.message.contains("other)"), "{}", err.message);
    }
}

#[test]
fn a_creators_own_withdrawal_is_not_put_on_the_moderators() {
    let e = Env::new();
    let (mut one, mut two) = (installed(&e, "ann/one", "1.0.0"), installed(&e, "bob/two", "1.0.0"));
    for m in ["ann/one", "bob/two"] {
        e.b.library_set_enabled(m, true).unwrap();
    }
    let serve = |seq, one: &Value, two: &Value| {
        serve_index(&e, seq, json!([{"ident": "ann/one", "releases": [one]}, {"ident": "bob/two", "releases": [two]}]), LIVE);
        e.b.index_refresh().unwrap();
    };
    one["withdrawn"] = json!(true);
    serve(1, &one, &two);
    serve(2, &one, &two);
    let told = bodies(&e, "withdrawn");
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].starts_with("ann/one 1.0.0 is no longer offered"), "{told:?}");
    assert!(e.b.library_list().unwrap().iter().all(|m| m.enabled), "it keeps working");

    one["revoked"] = json!({"at": "2027-01-14T00:00:00Z", "reason": "withdrawn"});
    two["revoked"] = json!({"at": "2027-01-14T00:00:00Z", "reason": "malware"});
    serve(3, &one, &two);
    assert_eq!(bodies(&e, "revoked"), ["Switched off because HorizonMods moderators revoked it: bob/two. Switched off because its creator withdrew it: ann/one."]);
}

#[test]
fn a_needed_mod_that_has_to_stay_off_is_not_asked_to_be_switched_on() {
    let e = Env::new();
    let (mut lib, adult) = (installed(&e, "bob/lib", "1.0.0"), installed(&e, "cid/adult", "1.0.0"));
    for (ident, need) in [("ann/app", "bob/lib"), ("dan/app", "cid/adult")] {
        let p = PackFolder::new(ident, "1.0.0").file("f", ident.as_bytes()).place("f", Some(&format!("game:/horizon/{ident}"))).needs(need, "*");
        e.b.library_install_from_file(e.pack(p, "app.hzpack").to_str().unwrap()).unwrap();
    }
    let said = |on: &str, off: &str| {
        e.b.library_set_enabled(on, true).unwrap();
        let said = (e.b.apply_preview(LaunchMode::Modded).unwrap_err().message, e.b.launch(LaunchMode::Modded).unwrap_err().message);
        wait_idle(&e.b);
        e.b.library_set_enabled(on, false).unwrap();
        assert_eq!(said.0, said.1);
        assert!(said.0.contains(&format!("{on} needs {off}")), "{}", said.0);
        said.0
    };
    assert!(said("ann/app", "bob/lib").contains("Switch it on in the Garage"), "it can be");
    lib["revoked"] = json!({"at": "2027-01-14T00:00:00Z", "reason": "withdrawn"});
    serve_index(&e, 1, json!([{"ident": "bob/lib", "releases": [lib]}, {"ident": "cid/adult", "nsfw": true, "releases": [adult]}]), LIVE);
    e.b.index_refresh().unwrap();
    assert_eq!(said("ann/app", "bob/lib"), "ann/app needs bob/lib. bob/lib 1.0.0 was withdrawn by its creator and stays off. Look for another version of it. Otherwise switch ann/app off.");
    assert_eq!(said("dan/app", "cid/adult"), "dan/app needs cid/adult. cid/adult is for people aged 18 and over. Sign in to switch it on. Otherwise switch dan/app off.");
}

#[test]
fn an_expired_index_fetched_just_now_is_not_blamed_on_the_connection() {
    let e = Env::new();
    let rel = installed(&e, "ann/one", "1.0.0");
    serve_index(&e, 1, json!([{"ident": "ann/one", "releases": [rel]}]), "2027-01-10T00:00:00Z");
    e.b.index_refresh().unwrap();
    assert_eq!(e.b.index_status().state, "expired");
    let err = e.b.catalog_install("ann/one", Some("1.0.0")).unwrap_err();
    assert!(err.message.contains("on our side"), "{}", err.message);
}

#[test]
fn a_mod_marked_18_plus_later_goes_off_for_a_player_under_18() {
    let e = Env::new();
    let rel = installed(&e, "ann/one", "1.0.0");
    e.b.library_set_enabled("ann/one", true).unwrap();
    for (k, v) in [("account.token", "tok"), ("account.handle", "young"), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    e.api.on("/v1/me", Ok(json!({"adult": false, "birthSet": true}).to_string()));
    e.b.account_age().unwrap();
    serve_index(&e, 1, json!([{"ident": "ann/one", "releases": [rel]}]), LIVE);
    e.b.index_refresh().unwrap();
    assert!(e.b.library_list().unwrap()[0].enabled, "no mark, no change");

    serve_index(&e, 2, json!([{"ident": "ann/one", "nsfw": true, "releases": [rel]}]), LIVE);
    e.b.index_refresh().unwrap();
    assert!(!e.b.library_list().unwrap()[0].enabled);
    assert_eq!(bodies(&e, "adult").len(), 1);
    assert!(e.b.library_set_enabled("ann/one", true).unwrap_err().message.contains("18 and over"));

    // an adult on the same PC gets it back
    e.api.on("/v1/me", Ok(json!({"adult": true, "birthSet": true}).to_string()));
    e.b.account_age().unwrap();
    assert!(e.b.library_list().unwrap()[0].enabled);
}

fn sign_in(e: &Env, handle: &str, me: Value) {
    e.b.account_sign_out().unwrap();
    for (k, v) in [("account.token", "tok"), ("account.handle", handle), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
    e.api.on("/v1/me", Ok(me.to_string()));
    e.b.account_age().unwrap();
}

/// ann/one is 18+ and on, bob/two is 18+ and off, cid/three is for everyone and on; an adult is signed in.
fn shared_pc() -> Env {
    let e = Env::new();
    let rels: Vec<Value> = ["ann/one", "bob/two", "cid/three"].iter().map(|i| installed(&e, i, "1.0.0")).collect();
    let adult = json!({"adult": true, "birthSet": true});
    sign_in(&e, "ann", adult);
    serve_index(&e, 1, json!([{"ident": "ann/one", "nsfw": true, "releases": [rels[0]]}, {"ident": "bob/two", "nsfw": true, "releases": [rels[1]]}, {"ident": "cid/three", "releases": [rels[2]]}]), LIVE);
    e.b.index_refresh().unwrap();
    for i in ["ann/one", "cid/three"] {
        e.b.library_set_enabled(i, true).unwrap();
    }
    e
}

fn on(e: &Env) -> Vec<String> {
    let mut on: Vec<String> = e.b.library_list().unwrap().into_iter().filter(|m| m.enabled).map(|m| m.ident).collect();
    on.sort();
    on
}

#[test]
fn mods_for_adults_go_off_with_the_adult_who_signs_out_and_come_back_with_them() {
    let e = shared_pc();
    assert_eq!(on(&e), ["ann/one", "cid/three"]);
    e.b.account_sign_out().unwrap();
    assert_eq!(on(&e), ["cid/three"]);
    assert_eq!(bodies(&e, "adult").len(), 1);
    let err = e.b.library_set_enabled("ann/one", true).unwrap_err();
    assert!(err.message.contains("Sign in to switch it on"), "{}", err.message);

    // someone under 18, and someone who gave no date of birth
    sign_in(&e, "young", json!({"adult": false, "birthSet": true}));
    assert_eq!(on(&e), ["cid/three"]);
    sign_in(&e, "nodate", json!({"adult": false, "birthSet": false}));
    assert_eq!(on(&e), ["cid/three"]);
    let err = e.b.library_set_enabled("ann/one", true).unwrap_err();
    assert!(err.message.contains("Show adult content in Discover"), "{}", err.message);

    sign_in(&e, "ann", json!({"adult": true, "birthSet": true}));
    assert_eq!(on(&e), ["ann/one", "cid/three"], "and what was off already stays off");
    let told = bodies(&e, "adult").len();
    e.b.hold_adult_mods();
    assert_eq!(bodies(&e, "adult").len(), told, "said once");
}

#[test]
fn an_adult_who_is_offline_keeps_their_mods_until_the_sign_in_runs_out() {
    let e = shared_pc();
    e.api.on("/v1/me", Err(crate::error::invalid("offline")));
    assert!(e.b.account_age().is_err());
    e.b.hold_adult_mods();
    assert_eq!(on(&e), ["ann/one", "cid/three"]);
    e.b.set_kv("account.verified", &(e.b.now() - 15 * 24 * 3600).to_string()).unwrap();
    e.b.hold_adult_mods();
    assert_eq!(on(&e), ["cid/three"]);
}

#[test]
fn right_after_the_update_a_signed_in_player_keeps_everything_until_the_server_answered() {
    let e = shared_pc();
    e.b.set_kv("account.adult", "").unwrap();
    e.b.hold_adult_mods();
    assert_eq!(on(&e), ["ann/one", "cid/three"]);
    e.b.expire_session();
    assert_eq!(on(&e), ["cid/three"]);
}

#[test]
fn a_mod_revoked_while_it_was_held_does_not_come_back() {
    let e = shared_pc();
    e.b.account_sign_out().unwrap();
    let mut rel = json!(null);
    for m in e.b.index_cached().unwrap().index.find_mod("ann/one").unwrap().releases.iter() {
        rel = serde_json::to_value(m).unwrap();
    }
    rel["revoked"] = json!({"at": "2027-01-14T00:00:00Z", "reason": "malware"});
    serve_index(&e, 2, json!([{"ident": "ann/one", "nsfw": true, "releases": [rel]}]), LIVE);
    e.b.index_refresh().unwrap();
    sign_in(&e, "ann", json!({"adult": true, "birthSet": true}));
    assert_eq!(on(&e), ["cid/three"]);
}

#[test]
fn a_guest_never_launches_one_that_was_on_before() {
    let e = shared_pc();
    // as an older version left it: signed out, and the mod still on
    for k in ["account.token", "account.handle", "account.verified", "account.adult"] {
        e.b.set_kv(k, "").unwrap();
    }
    assert_eq!(on(&e), ["ann/one", "cid/three"]);
    let _ = e.b.launch(LaunchMode::Modded);
    assert_eq!(on(&e), ["cid/three"]);
}

#[test]
fn a_loadout_shared_by_an_adult_does_not_switch_18_plus_mods_on_for_someone_under_18() {
    let e = shared_pc();
    let first = e.b.loadouts_list().unwrap().into_iter().find(|l| l.active).unwrap();
    let file = e.scratch.path().join("night.hzloadout");
    e.b.loadouts_export(&first.id, file.to_str().unwrap()).unwrap();

    sign_in(&e, "young", json!({"adult": false, "birthSet": true}));
    let imported = e.b.loadouts_import(file.to_str().unwrap()).unwrap();
    assert_eq!(imported.enabled_count, 1, "only cid/three is on in the imported copy");
    e.b.loadouts_activate(&imported.id).unwrap();
    assert_eq!(on(&e), ["cid/three"]);

    // a loadout that has one on all the same (as an older version may have left it) is held as it is switched to
    let id: i64 = first.id.parse().unwrap();
    let mut entries = e.b.vault().entries(id).unwrap();
    entries.iter_mut().filter(|x| x.ident == "ann/one").for_each(|x| x.enabled = true);
    e.b.vault().set_entries(id, &entries).unwrap();
    e.b.loadouts_activate(&first.id).unwrap();
    assert_eq!(on(&e), ["cid/three"]);

    // and the adult gets both loadouts back as they were
    sign_in(&e, "ann", json!({"adult": true, "birthSet": true}));
    assert_eq!(on(&e), ["ann/one", "cid/three"]);
    e.b.loadouts_activate(&imported.id).unwrap();
    assert_eq!(on(&e), ["ann/one", "cid/three"]);
}

#[test]
fn without_a_readable_index_18_plus_mods_stay_off_for_a_guest() {
    let e = Env::new();
    let rel = installed(&e, "ann/one", "1.0.0");
    serve_index(&e, 1, json!([{"ident": "ann/one", "nsfw": true, "releases": [rel]}]), LIVE);
    e.b.index_refresh().unwrap();
    sign_in(&e, "ann", json!({"adult": true, "birthSet": true}));
    e.b.library_set_enabled("ann/one", true).unwrap();
    e.b.account_sign_out().unwrap();
    assert!(!e.b.library_list().unwrap()[0].enabled);
    // the list that says which mods are 18+ is gone (damaged, or its signature cannot be checked now)
    std::fs::write(e.root.join("index.json"), b"damaged").unwrap();
    e.b.index.forget();
    assert!(e.b.index_cached().is_none());
    e.b.hold_adult_mods();
    assert!(!e.b.library_list().unwrap()[0].enabled, "a guest does not get it back");
    serve_index(&e, 2, json!([{"ident": "ann/one", "nsfw": true, "releases": [rel]}]), LIVE);
    e.b.index_refresh().unwrap();
    sign_in(&e, "ann", json!({"adult": true, "birthSet": true}));
    assert!(e.b.library_list().unwrap()[0].enabled, "and the adult still does");
}

#[test]
fn a_copy_of_a_loadout_made_while_18_plus_mods_are_held_gets_them_back_too() {
    let e = Env::new();
    let rel = installed(&e, "ann/one", "1.0.0");
    serve_index(&e, 1, json!([{"ident": "ann/one", "nsfw": true, "releases": [rel]}]), LIVE);
    e.b.index_refresh().unwrap();
    sign_in(&e, "ann", json!({"adult": true, "birthSet": true}));
    e.b.library_set_enabled("ann/one", true).unwrap();
    e.b.account_sign_out().unwrap();
    let first = e.b.loadouts_list().unwrap()[0].id.clone();
    let copy = e.b.loadouts_duplicate(&first).unwrap();
    sign_in(&e, "ann", json!({"adult": true, "birthSet": true}));
    let on = e.b.vault().entries(copy.id.parse().unwrap()).unwrap();
    assert!(on.iter().all(|x| x.enabled), "{on:?}");
}
