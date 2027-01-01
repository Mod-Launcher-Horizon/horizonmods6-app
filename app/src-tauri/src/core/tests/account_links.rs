//! Accounts that share a PC, sessions that ended, and refusals said once.
use super::*;

fn sign_in(e: &Env, handle: &str) {
    for (k, v) in [("account.token", "tok"), ("account.handle", handle), ("account.verified", &e.b.now().to_string())] {
        e.b.set_kv(k, v).unwrap();
    }
}

#[test]
fn an_ended_session_signs_out_with_the_words_the_app_shows() {
    let e = Env::new();
    sign_in(&e, "ann");
    e.api.on("me/security", Err(crate::error::invalid("This session was ended, sign in again.")));
    assert!(e.b.account_security().is_err());
    assert!(matches!(e.b.account_get(), super::super::dto::Account::Guest));
}

/// Making a Fluxer account first, with a mail to confirm, takes longer than five minutes.
#[test]
fn the_browser_may_come_back_for_as_long_as_the_sign_in_can_be_finished() {
    use std::io::{Read, Write};
    let e = Env::new();
    e.api.on("auth/exchange", Ok(json!({"token": "tok", "user": {"handle": "ann"}}).to_string()));
    let wait = |state: &str| {
        e.b.set_kv("auth.state", &format!("{state} {} v", e.b.now())).unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (port, b) = (listener.local_addr().unwrap().port(), e.b.clone());
        let started = std::sync::Arc::new(std::sync::Barrier::new(2));
        let here = started.clone();
        let waiting = std::thread::spawn(move || {
            here.wait();
            b.await_browser(&listener);
        });
        started.wait();
        std::thread::sleep(std::time::Duration::from_millis(300)); // it has looked at the clock
        (port, waiting)
    };
    let (port, waiting) = wait("one");
    e.clock.advance(14 * 60);
    std::thread::sleep(std::time::Duration::from_millis(500));
    let mut browser = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    browser.write_all(b"GET /auth?code=c&state=one HTTP/1.1\r\n\r\n").unwrap();
    let mut page = String::new();
    browser.read_to_string(&mut page).unwrap();
    assert!(page.contains("You are signed in"), "{page}");
    waiting.join().unwrap();
    // one that nobody finishes does not wait for ever
    let (_, waiting) = wait("two");
    e.clock.advance(16 * 60);
    wait_until("the wait to end", || waiting.is_finished());
}

/// A page already open in the browser is the one where someone just made their Fluxer account: a second press of Sign in must not end it.
#[test]
fn pressing_sign_in_twice_leaves_the_first_page_usable() {
    let e = Env::new();
    e.api.on("auth/exchange", Ok(json!({"token": "tok", "user": {"handle": "ann"}}).to_string()));
    let first = e.b.start_sign_in().unwrap();
    e.clock.advance(4 * 60);
    assert_eq!(e.b.start_sign_in().unwrap(), first);
    e.b.account_complete_sign_in("code", &first.0).unwrap();
    // finished, or too old to be finished: the next one is new
    let second = e.b.start_sign_in().unwrap();
    assert_ne!(second, first);
    e.clock.advance(16 * 60);
    assert!(e.b.account_complete_sign_in("code", &second.0).is_err());
    assert_ne!(e.b.start_sign_in().unwrap(), second);
}

#[test]
fn switching_accounts_raises_no_new_sign_in_alarm_but_a_new_one_does() {
    let e = Env::new();
    let look = |handle: &str, ids: &[&str]| {
        sign_in(&e, handle);
        let sessions: Vec<Value> = ids.iter().map(|i| json!({"id": i, "label": i, "current": false})).collect();
        e.api.on("me/security", Ok(json!({"level": "basic", "passkeys": [], "sessions": sessions}).to_string()));
        e.b.account_security().unwrap();
        e.b.vault().notices(true).unwrap().into_iter().filter(|n| n.kind == "security").count()
    };
    assert_eq!(look("ann", &["a1"]), 0);
    assert_eq!(look("bob", &["b1", "b2"]), 0);
    assert_eq!(look("ann", &["a1"]), 0);
    assert_eq!(look("bob", &["b1", "b2", "b3"]), 1);
}

#[test]
fn an_adult_refusal_gives_no_sign_in_advice_to_someone_who_gave_their_birth_date() {
    let e = Env::new();
    let refusal = "This mod is for people aged 18 and over. Sign in and turn on \"Show adult content in Discover\" in Settings: it asks for your date of birth once.";
    e.api.on("mods/ann/one", Err(crate::error::invalid(refusal)));
    let said = || crate::error::user_message(&e.b.catalog_detail("ann/one").unwrap_err());
    assert_eq!(said(), refusal, "a guest");
    sign_in(&e, "ann");
    assert_eq!(said(), refusal, "not known yet");
    e.api.on("/me", Ok(json!({"adult": false, "birthSet": true}).to_string()));
    e.b.account_age().unwrap();
    assert_eq!(said(), "This mod is for people aged 18 and over.");
}

#[test]
fn deleting_the_account_needs_the_server_to_agree_and_then_signs_out_here() {
    let e = Env::new();
    assert!(e.b.account_delete("ann").is_err(), "a guest has none");
    sign_in(&e, "ann");
    e.api.on("me/delete", Err(crate::error::invalid("Type your own name to delete the account.")));
    assert!(e.b.account_delete("bob").is_err());
    assert!(matches!(e.b.account_get(), super::super::dto::Account::Member { .. }), "refused: still signed in");
    e.api.on("me/delete", Ok("{\"ok\":true}".into()));
    assert!(matches!(e.b.account_delete(" ann ").unwrap(), super::super::dto::Account::Guest));
    assert!(lock(&e.api.seen).iter().any(|s| s.starts_with("POST ") && s.ends_with("/me/delete")));
}

#[test]
fn a_bundle_is_asked_for_by_its_code_and_18_plus_mods_only_when_shown() {
    let e = Env::new();
    assert!(e.b.catalog_bundle("../me").is_err() && e.b.catalog_bundle("DUSK2").is_err());
    e.api.on("bundles/DUSK23", Ok(json!({"code": "DUSK23", "title": "Night Drive", "blurb": "", "curator": "ann", "idents": ["ann/one"]}).to_string()));
    assert_eq!(e.b.catalog_bundle("dusk23").unwrap()["title"], "Night Drive");
    assert!(lock(&e.api.seen).iter().any(|s| s.ends_with("/bundles/DUSK23")), "without nsfw for someone who does not show 18+ mods");
}

#[test]
fn an_adult_who_hides_18_plus_mods_is_told_why_a_bundle_of_them_does_not_open() {
    let e = Env::new();
    let no_such = || Err(crate::error::not_found("No such bundle."));
    e.api.on("bundles/ZNF4Q8", no_such());
    e.api.on("bundles/ZNF4Q8?nsfw=1", Ok(json!({"code": "ZNF4Q8", "title": "After dark", "blurb": "", "curator": "ann", "idents": ["ann/one"]}).to_string()));
    let asked_shown = || lock(&e.api.seen).iter().filter(|s| s.contains("nsfw=1")).count();
    let message = |code: &str| e.b.catalog_bundle(code).unwrap_err().message;

    // a guest, and someone under 18, learn nothing more, and nothing more is asked of the server
    assert_eq!(message("ZNF4Q8"), "No such bundle.");
    sign_in(&e, "young");
    for (k, v) in [("account.minor", "1"), ("account.adult", "0")] {
        e.b.set_kv(k, v).unwrap();
    }
    assert_eq!(message("ZNF4Q8"), "No such bundle.");
    assert_eq!(asked_shown(), 0);

    sign_in(&e, "ann");
    for (k, v) in [("account.minor", ""), ("account.adult", "1")] {
        e.b.set_kv(k, v).unwrap();
    }
    let told = message("znf4q8");
    assert!(told.contains("for people aged 18 and over") && told.contains("Settings"), "{told}");
    // a code that is not there for an adult either stays "no such bundle"
    e.api.on("bundles/ABC234", no_such());
    assert_eq!(message("ABC234"), "No such bundle.");
}

#[test]
fn a_session_the_server_still_accepts_does_not_run_out_after_two_weeks() {
    let e = Env::new();
    sign_in(&e, "ann");
    e.api.on("me/security", Ok(json!({"level": "basic", "passkeys": [], "sessions": []}).to_string()));
    let member = || matches!(e.b.account_get(), super::super::dto::Account::Member { .. });
    for _ in 0..3 {
        e.clock.advance(10 * 24 * 3600);
        e.b.account_security().unwrap();
        assert!(member());
    }
    // An answer that comes after signing out signs nobody in again.
    e.b.account_sign_out().unwrap();
    e.b.gateway(crate::core::api::ApiRequest::get(String::new()).with_token(Some("tok".into())), "me/security").unwrap();
    assert_eq!(e.b.kv("account.verified").unwrap_or_default(), "");
}

#[test]
fn a_session_that_ran_out_offline_is_signed_out_with_a_message() {
    let e = Env::new();
    sign_in(&e, "ann");
    e.clock.advance(15 * 24 * 3600);
    assert!(e.b.account_security().is_err());
    assert_eq!(e.b.notices_unread().unwrap().iter().filter(|n| n.body.starts_with("You've been logged out")).count(), 1);
    assert!(e.b.token().is_none());
}
