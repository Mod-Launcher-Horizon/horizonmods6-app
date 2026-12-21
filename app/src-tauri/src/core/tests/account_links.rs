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
    let refusal = "This mod is for people aged 18 and over. Sign in and give your date of birth to open it.";
    e.api.on("mods/ann/one", Err(crate::error::invalid(refusal)));
    let said = || crate::error::user_message(&e.b.catalog_detail("ann/one").unwrap_err());
    assert_eq!(said(), refusal, "a guest");
    sign_in(&e, "ann");
    assert_eq!(said(), refusal, "not known yet");
    e.api.on("/me", Ok(json!({"adult": false, "birthSet": true}).to_string()));
    e.b.account_age().unwrap();
    assert_eq!(said(), "This mod is for people aged 18 and over.");
}
