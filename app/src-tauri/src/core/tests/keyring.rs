//! The saved sign-in on Linux: sealed with a key from the password store, which here is a stand-in.
#![cfg(not(windows))]
use super::*;
use crate::core::dto::Account;
use crate::core::keyring::{Ask, KeyError, KeyStore};
use hz_vault::SealKey;

/// A password store: `open` is what it answers with, `asked` every question it got.
struct FakeStore {
    open: Mutex<Result<Option<[u8; 32]>, KeyError>>,
    asked: Mutex<Vec<Ask>>,
}

impl FakeStore {
    fn new(open: Result<Option<[u8; 32]>, KeyError>) -> Arc<Self> {
        Arc::new(Self { open: Mutex::new(open), asked: Mutex::default() })
    }
}

impl KeyStore for FakeStore {
    fn key(&self, ask: Ask) -> Result<SealKey, KeyError> {
        lock(&self.asked).push(ask);
        let mut open = lock(&self.open);
        match (*open)? {
            Some(k) => Ok(SealKey(k)),
            None if ask == Ask::Existing => Err(KeyError::Missing),
            None => {
                *open = Ok(Some([9; 32]));
                Ok(SealKey([9; 32]))
            }
        }
    }
}

/// The same data folder with this password store, as after a restart of the launcher.
fn start(e: &Env, store: &Arc<FakeStore>) -> Arc<Backend> {
    let deps = Deps {
        notifier: e.rec.clone(),
        api: e.api.clone(),
        http: e.http.clone(),
        clock: e.clock.clone(),
        procs: e.procs.clone(),
        probe: Arc::new(DiskProbe(e.scratch.path().join("pd"))),
        spawner: e.spawner.clone(),
        verifier: Verifier::embedded().unwrap(),
        index_verifier: hz_index::IndexVerifier::new(&[]).unwrap(),
        keys: store.clone(),
    };
    Backend::open(&e.root, deps).unwrap()
}

fn sign_in(e: &Env, b: &Arc<Backend>) {
    b.account_sign_in().unwrap();
    let state = b.kv("auth.state").unwrap().split(' ').next().unwrap().to_owned();
    e.api.on("auth/exchange", Ok(json!({"token": "tok-secret", "user": {"handle": "ann"}}).to_string()));
    b.account_complete_sign_in("code", &state).unwrap();
}

fn stored(b: &Backend) -> String {
    b.kv("account.token").unwrap_or_default()
}
fn member(b: &Backend) -> bool {
    matches!(b.account_get(), Account::Member { .. })
}
fn told(b: &Backend, text: &str) -> usize {
    b.notices_unread().unwrap().iter().filter(|n| n.body.contains(text)).count()
}

#[test]
fn a_sign_in_is_sealed_and_still_there_after_a_restart() {
    let e = Env::new();
    let store = FakeStore::new(Ok(None));
    let b = start(&e, &store);
    sign_in(&e, &b);
    assert!(stored(&b).starts_with("keyring:"), "{}", stored(&b));
    assert_eq!(told(&b, "without encryption"), 0);

    let b = start(&e, &store);
    assert_eq!(b.token().as_deref(), Some("tok-secret"));
    assert!(member(&b));
    b.unlock_saved_sign_in("account.token");
    assert_eq!(b.notices_unread().unwrap().len(), 0);
    b.account_sign_out().unwrap();
    assert_eq!((b.token(), stored(&b).as_str()), (None, ""));
}

#[test]
fn without_a_password_store_signing_in_works_and_says_so_once() {
    let e = Env::new();
    let store = FakeStore::new(Err(KeyError::NoStore));
    let b = start(&e, &store);
    sign_in(&e, &b);
    sign_in(&e, &b);
    assert!(member(&b) && stored(&b) == "plain:tok-secret");
    assert_eq!(told(&b, "without encryption"), 1);
    assert!(!b.notices_unread().unwrap().iter().any(|n| n.body.contains("tok-secret")));

    // the store is there at a later start: sealed then, without a window
    let store = FakeStore::new(Ok(None));
    let b = start(&e, &store);
    b.unlock_saved_sign_in("account.token");
    assert_eq!(*lock(&store.asked), [Ask::Quietly]);
    assert!(stored(&b).starts_with("keyring:") && b.token().as_deref() == Some("tok-secret"));
}

#[test]
fn a_locked_or_emptied_store_keeps_the_saved_sign_in_and_explains() {
    let e = Env::new();
    let b = start(&e, &FakeStore::new(Ok(Some([4; 32]))));
    sign_in(&e, &b);
    let sealed = stored(&b);
    for (open, text) in [(Err(KeyError::Locked), "is locked"), (Err(KeyError::NoStore), "does not answer"), (Ok(None), "no longer in"), (Ok(Some([5; 32])), "no longer in")] {
        let b = start(&e, &FakeStore::new(open));
        b.unlock_saved_sign_in("account.token");
        assert!(b.token().is_none() && !member(&b), "{text}");
        assert_eq!(told(&b, text), 1, "{text}");
        assert_eq!(stored(&b), sealed, "it is there for when the store opens");
        b.notices_read(&b.notices_unread().unwrap().iter().map(|n| n.id).collect::<Vec<_>>()).unwrap();
    }
    assert!(member(&start(&e, &FakeStore::new(Ok(Some([4; 32]))))));
}

#[test]
fn a_guest_is_never_asked_for_a_password() {
    let e = Env::new();
    let store = FakeStore::new(Ok(None));
    let b = start(&e, &store);
    b.unlock_saved_sign_in("account.token");
    assert!(b.token().is_none() && !member(&b));
    assert!(lock(&store.asked).is_empty());
}
