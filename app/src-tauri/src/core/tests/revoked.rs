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

    // an adult on the same PC can use it
    e.api.on("/v1/me", Ok(json!({"adult": true, "birthSet": true}).to_string()));
    e.b.account_age().unwrap();
    e.b.library_set_enabled("ann/one", true).unwrap();
}
