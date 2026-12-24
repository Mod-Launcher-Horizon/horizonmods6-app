//! The key that seals the saved sign-in on Linux. It lives in the desktop's password store (the Secret Service: KWallet,
//! GNOME Keyring, KeePassXC), and vault.db holds only what it seals, so a copy of the data folder carries no usable token.
//! Windows needs none of this: DPAPI does it (hz-vault secret.rs).
//!
//! It does not stop a program that runs as the same person while the store is open: that one can ask the store too.
//! Asking the store can put its password window on screen, so it happens on a thread of its own, never with the vault locked.
use super::{Backend, lock};
use hz_vault::SealKey;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// How far a caller goes to get the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// The key that must be there already; the store may ask for its password.
    Existing,
    /// Makes one if there is none, and never shows a window.
    Quietly,
    /// Makes one if there is none; the store may ask for its password.
    Create,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyError {
    /// This system has no password store, or it does not answer.
    NoStore,
    /// There is a store, but it stayed locked or the person closed its window.
    Locked,
    /// The store is open and does not hold the key.
    Missing,
}

pub trait KeyStore: Send + Sync {
    /// May wait for the person as long as the store's own window is open.
    fn key(&self, ask: Ask) -> Result<SealKey, KeyError>;
}

/// No password store: secrets are kept as they are (on Windows DPAPI seals them without one).
pub struct NoKeyStore;

impl KeyStore for NoKeyStore {
    fn key(&self, _: Ask) -> Result<SealKey, KeyError> {
        Err(KeyError::NoStore)
    }
}

pub(crate) fn system() -> Arc<dyn KeyStore> {
    #[cfg(target_os = "linux")]
    return Arc::new(secret_service::DesktopStore);
    #[cfg(not(target_os = "linux"))]
    Arc::new(NoKeyStore)
}

#[derive(Default)]
struct State {
    asking: bool,
    /// The last answer. A refusal stays until someone signs in: nobody wants the same window at every click.
    got: Option<Result<SealKey, KeyError>>,
}

/// The key once the store gave it, shared by everyone who waits for it: the store is asked once at a time.
#[derive(Default)]
pub(crate) struct KeyCell(Arc<(Mutex<State>, Condvar)>);

impl KeyCell {
    /// The key, waiting at most `wait` for it; the question goes on after that. None: not answered yet.
    pub(crate) fn get(&self, store: &Arc<dyn KeyStore>, ask: Ask, wait: Duration) -> Option<Result<SealKey, KeyError>> {
        let until = Instant::now() + wait;
        let (state, changed) = &*self.0;
        let mut s = lock(state);
        // One question at a time. A refusal somebody else got is no answer here if this caller may go further than they did.
        let mut asked = false;
        loop {
            if !s.asking {
                match &s.got {
                    Some(Ok(key)) => return Some(Ok(key.clone())),
                    Some(Err(e)) if asked || ask == Ask::Existing => return Some(Err(*e)),
                    _ => {
                        s.asking = true;
                        asked = true;
                        let (cell, store) = (Arc::clone(&self.0), Arc::clone(store));
                        std::thread::spawn(move || {
                            // a panic in the store's client must not leave everyone waiting
                            let got = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| store.key(ask))).unwrap_or(Err(KeyError::NoStore));
                            let mut s = lock(&cell.0);
                            s.asking = false;
                            s.got = Some(got);
                            cell.1.notify_all();
                        });
                    }
                }
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            s = changed.wait_timeout(s, left).unwrap_or_else(|e| e.into_inner()).0;
        }
    }
}

/// For a call the page waits for: an open store answers well within this.
const SHORT: Duration = Duration::from_secs(3);
/// For a sign-in, which happens while the person is there to type the store's password.
const PATIENT: Duration = Duration::from_secs(120);

impl Backend {
    /// The key to read a sealed sign-in with. None when it is not needed, not there, or the store's window is still open.
    pub(crate) fn key_to_read(&self, setting: &str) -> Option<SealKey> {
        if !self.vault().secret_needs_key(setting).unwrap_or(false) {
            return None;
        }
        self.seal_key.get(&self.deps.keys, Ask::Existing, SHORT)?.ok()
    }

    /// The key to seal a new sign-in with; without one it is kept as it is, and the person is told so once.
    pub(crate) fn key_to_seal(&self) -> Option<SealKey> {
        if cfg!(windows) {
            return None;
        }
        let why = match self.seal_key.get(&self.deps.keys, Ask::Create, PATIENT) {
            Some(Ok(key)) => return Some(key),
            Some(Err(KeyError::NoStore)) => "this system has no password store running (such as KWallet or GNOME Keyring)",
            _ => "your password store is locked",
        };
        if self.kv(TOLD_PLAIN).as_deref() != Some(why) {
            let _ = self.set_kv(TOLD_PLAIN, why);
            self.notice("storage", &format!("You are signed in, but {why}, so the sign-in is saved without encryption in HorizonMods' data folder. It is encrypted by itself once the store is open when HorizonMods starts."));
        }
        None
    }

    /// At start, on its own thread: opens a sealed sign-in, however long the person takes to unlock the store, and seals one
    /// that is still in plain text if that takes no window.
    pub(crate) fn unlock_saved_sign_in(&self, setting: &str) {
        let (saved, sealed) = {
            let v = self.vault();
            (v.setting(setting).ok().flatten().is_some_and(|s| !s.is_empty()), v.secret_needs_key(setting).unwrap_or(false))
        };
        if !saved || cfg!(windows) {
            return;
        }
        if !sealed {
            if let Some(Ok(key)) = self.seal_key.get(&self.deps.keys, Ask::Quietly, PATIENT) {
                // reading seals it in place
                let _ = self.vault().secret(setting, Some(&key));
                let _ = self.set_kv(TOLD_PLAIN, "");
            }
            return;
        }
        let started = Instant::now();
        let got = loop {
            if let Some(got) = self.seal_key.get(&self.deps.keys, Ask::Existing, PATIENT) {
                break got;
            }
        };
        match got {
            Ok(key) if self.vault().secret(setting, Some(&key)).is_ok() => {
                // The page asked before the store was open and was told nobody is signed in.
                if started.elapsed() >= SHORT {
                    self.emit("account", &self.account_get());
                }
            }
            Err(KeyError::Locked) => self.notice("account", "Your password store is locked, so your saved sign-in could not be opened. Unlock it and start HorizonMods again, or sign in again."),
            Err(KeyError::NoStore) => self.notice("account", "Your password store does not answer, so your saved sign-in could not be opened. Start it and then HorizonMods again, or sign in again."),
            Ok(_) | Err(KeyError::Missing) => self.notice("account", "The key to your saved sign-in is no longer in your password store. Sign in again."),
        }
    }
}

/// Why the person was last told that their sign-in is not encrypted, so that each reason is told once.
const TOLD_PLAIN: &str = "account.token.plain";

#[cfg(target_os = "linux")]
mod secret_service {
    use super::{Ask, KeyError, KeyStore, SealKey};
    use secret_service::blocking::{Item, SecretService};
    use secret_service::{EncryptionType, Error};
    use std::collections::HashMap;

    /// What the key is found by. The label is what the person reads in their password store.
    const APPLICATION: &str = "io.github.mod-launcher-horizon.horizonmods";
    const LABEL: &str = "HorizonMods: key for your saved sign-in";

    fn attributes() -> HashMap<&'static str, &'static str> {
        HashMap::from([("application", APPLICATION), ("purpose", "sign-in-key")])
    }

    pub(super) struct DesktopStore;

    impl KeyStore for DesktopStore {
        fn key(&self, ask: Ask) -> Result<SealKey, KeyError> {
            // Encrypted on its way over the session bus too.
            let store = SecretService::connect(EncryptionType::Dh).map_err(why)?;
            let found = store.search_items(attributes()).map_err(why)?;
            let mut items = found.unlocked;
            if items.is_empty() && !found.locked.is_empty() {
                if ask == Ask::Quietly {
                    return Err(KeyError::Locked);
                }
                items = found.locked;
                for i in &items {
                    i.unlock().map_err(why)?;
                }
            }
            // Should there ever be two, every start must pick the same one: the oldest.
            items.sort_by_key(|i| i.get_created().unwrap_or(u64::MAX));
            if let Some(key) = items.iter().find_map(read) {
                return Ok(key);
            }
            if ask == Ask::Existing {
                return Err(KeyError::Missing);
            }
            let quiet = ask == Ask::Quietly;
            let home = match store.get_default_collection() {
                Ok(c) => c,
                // a desktop where nobody has used the store yet: making one asks for its password
                Err(Error::NoResult) if !quiet => store.create_collection("Default keyring", "default").map_err(why)?,
                Err(Error::NoResult) => return Err(KeyError::Locked),
                Err(e) => return Err(why(e)),
            };
            if home.is_locked().map_err(why)? {
                if quiet {
                    return Err(KeyError::Locked);
                }
                home.unlock().map_err(why)?;
            }
            let mut key = [0u8; 32];
            getrandom::fill(&mut key).map_err(|_| KeyError::NoStore)?;
            let made = home.create_item(LABEL, attributes(), &key, false, "application/octet-stream").map_err(why)?;
            // Only a key that comes back is worth sealing anything with.
            match read(&made) {
                Some(k) if k.0 == key => Ok(k),
                _ => Err(KeyError::NoStore),
            }
        }
    }

    fn read(item: &Item<'_>) -> Option<SealKey> {
        item.get_secret().ok()?.try_into().ok().map(SealKey)
    }

    fn why(e: Error) -> KeyError {
        match e {
            Error::Locked | Error::Prompt | Error::PromptDisconnected => KeyError::Locked,
            _ => KeyError::NoStore,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    struct Slow(AtomicUsize, Duration, Result<u8, KeyError>);
    impl KeyStore for Slow {
        fn key(&self, _: Ask) -> Result<SealKey, KeyError> {
            self.0.fetch_add(1, SeqCst);
            std::thread::sleep(self.1);
            self.2.map(|b| SealKey([b; 32]))
        }
    }

    #[test]
    fn a_slow_store_is_asked_once_and_holds_nobody_longer_than_they_wait() {
        let slow = Arc::new(Slow(AtomicUsize::new(0), Duration::from_millis(400), Ok(5)));
        let store: Arc<dyn KeyStore> = slow.clone();
        let cell = KeyCell::default();
        let t = Instant::now();
        assert!(cell.get(&store, Ask::Existing, Duration::from_millis(20)).is_none(), "its window is still open");
        assert!(t.elapsed() < Duration::from_millis(300));
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| assert_eq!(cell.get(&store, Ask::Create, Duration::from_secs(20)).unwrap().unwrap().0, [5; 32]));
            }
        });
        assert_eq!(slow.0.load(SeqCst), 1);
    }

    #[test]
    fn a_refusal_is_not_asked_about_again_until_someone_signs_in() {
        let no = Arc::new(Slow(AtomicUsize::new(0), Duration::ZERO, Err(KeyError::Locked)));
        let store: Arc<dyn KeyStore> = no.clone();
        let cell = KeyCell::default();
        let ask = |a| cell.get(&store, a, Duration::from_secs(20)).unwrap().map(|_| ()).unwrap_err();
        assert_eq!((ask(Ask::Existing), ask(Ask::Existing)), (KeyError::Locked, KeyError::Locked));
        assert_eq!(no.0.load(SeqCst), 1);
        assert_eq!(ask(Ask::Create), KeyError::Locked);
        assert_eq!(no.0.load(SeqCst), 2);
    }

    /// Against a real password store: only on request (HZ_TEST_KEYRING=1, on a session bus of its own), as it writes to it.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "writes to the password store of the session it runs in"]
    fn the_desktop_store_keeps_one_key() {
        assert_eq!(std::env::var("HZ_TEST_KEYRING").as_deref(), Ok("1"), "run this on a session bus of its own");
        let s = super::secret_service::DesktopStore;
        assert_eq!(s.key(Ask::Existing).unwrap_err(), KeyError::Missing);
        let made = s.key(Ask::Quietly).unwrap();
        for ask in [Ask::Existing, Ask::Quietly, Ask::Create] {
            assert_eq!(s.key(ask).unwrap().0, made.0);
        }
    }
}
