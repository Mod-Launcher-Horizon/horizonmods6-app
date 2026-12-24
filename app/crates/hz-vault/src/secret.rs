//! Secrets kept in the settings table (the account token). On Windows they are sealed with DPAPI for the signed-in Windows
//! user, so a copy of vault.db (a backup, another account on the PC, a program that reads files) does not carry a usable token.
//! Elsewhere the caller brings a key it keeps in the desktop's password store, and the value is sealed with it
//! (AES-256-GCM). Without such a store it is kept as it is, marked `plain:` so that is plain to see.
use crate::{Result, VaultError};

/// The key a secret is sealed with on systems without DPAPI. Windows ignores it.
#[derive(Clone)]
pub struct SealKey(pub [u8; 32]);

impl std::fmt::Debug for SealKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SealKey(..)")
    }
}

/// What a stored value turned out to be.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Opened {
    /// Stored the way this build stores secrets.
    Current(String),
    /// In plain text although it could be sealed (an older version, or no password store then): it is sealed right away.
    Legacy(String),
}

#[cfg(windows)]
const SEALED: &str = "dpapi:";
#[cfg(not(windows))]
const SEALED: &str = "keyring:";
/// Neither DPAPI nor a password store: nothing is protected, and the prefix says so.
const PLAIN: &str = "plain:";

#[cfg(windows)]
pub(crate) fn seal(secret: &str, _key: Option<&SealKey>) -> Result<String> {
    use base64::Engine;
    let blob = dpapi::protect(secret.as_bytes()).map_err(|e| VaultError::Invalid(format!("could not protect a secret: {e}")))?;
    Ok(format!("{SEALED}{}", base64::engine::general_purpose::STANDARD.encode(blob)))
}

#[cfg(not(windows))]
pub(crate) fn seal(secret: &str, key: Option<&SealKey>) -> Result<String> {
    use base64::Engine;
    let Some(key) = key else { return Ok(format!("{PLAIN}{secret}")) };
    let blob = gcm::seal(key, secret.as_bytes()).ok_or_else(|| VaultError::Invalid("could not protect a secret".into()))?;
    Ok(format!("{SEALED}{}", base64::engine::general_purpose::STANDARD.encode(blob)))
}

/// Whether a stored value needs the key from the password store to be read.
pub(crate) fn needs_key(stored: &str) -> bool {
    cfg!(not(windows)) && stored.starts_with("keyring:")
}

#[cfg_attr(windows, allow(unused_variables))]
pub(crate) fn open(stored: &str, key: Option<&SealKey>) -> Result<Opened> {
    #[cfg(not(windows))]
    if let Some(b64) = stored.strip_prefix(SEALED) {
        use base64::Engine;
        let key = key.ok_or_else(|| VaultError::Invalid("a sealed secret needs its key from the password store".into()))?;
        let blob = base64::engine::general_purpose::STANDARD.decode(b64).map_err(|_| VaultError::Invalid("a sealed secret is damaged".into()))?;
        return gcm::open(key, &blob)
            .and_then(|b| String::from_utf8(b).ok())
            .map(Opened::Current)
            .ok_or_else(|| VaultError::Invalid("a sealed secret is damaged, or was sealed with another key".into()));
    }
    #[cfg(windows)]
    if stored.starts_with("keyring:") {
        return Err(VaultError::Invalid("a secret sealed on Linux cannot be opened here".into()));
    }
    #[cfg(windows)]
    if let Some(b64) = stored.strip_prefix(SEALED) {
        use base64::Engine;
        let damaged = || VaultError::Invalid("a sealed secret is damaged".into());
        let blob = base64::engine::general_purpose::STANDARD.decode(b64).map_err(|_| damaged())?;
        // another Windows account, or vault.db copied from another PC
        let bytes = dpapi::unprotect(&blob).map_err(|_| VaultError::Invalid("a sealed secret can only be opened by the Windows account that stored it".into()))?;
        return String::from_utf8(bytes).map(Opened::Current).map_err(|_| damaged());
    }
    #[cfg(not(windows))]
    if stored.starts_with("dpapi:") {
        return Err(VaultError::Invalid("a secret sealed on Windows cannot be opened here".into()));
    }
    match stored.strip_prefix(PLAIN) {
        // where it can be sealed, a passthrough value is treated like any plain one
        Some(s) if cfg!(not(windows)) && key.is_none() => Ok(Opened::Current(s.to_owned())),
        Some(s) => Ok(Opened::Legacy(s.to_owned())),
        None => Ok(Opened::Legacy(stored.to_owned())),
    }
}

#[cfg(not(windows))]
mod gcm {
    use super::SealKey;
    use aes_gcm::aead::{Aead, KeyInit, Payload};
    use aes_gcm::{Aes256Gcm, Nonce};

    /// Ties the value to this use, as the entropy does for DPAPI.
    const PURPOSE: &[u8] = b"HorizonMods vault secret";
    const NONCE: usize = 12;

    /// A fresh random nonce, then the ciphertext with its tag.
    pub(super) fn seal(key: &SealKey, data: &[u8]) -> Option<Vec<u8>> {
        let mut nonce = [0u8; NONCE];
        getrandom::fill(&mut nonce).ok()?;
        let sealed = Aes256Gcm::new(&key.0.into()).encrypt(&Nonce::from(nonce), Payload { msg: data, aad: PURPOSE }).ok()?;
        Some([nonce.as_slice(), &sealed].concat())
    }

    pub(super) fn open(key: &SealKey, blob: &[u8]) -> Option<Vec<u8>> {
        let (nonce, sealed) = blob.split_at_checked(NONCE)?;
        let nonce: [u8; NONCE] = nonce.try_into().ok()?;
        Aes256Gcm::new(&key.0.into()).decrypt(&Nonce::from(nonce), Payload { msg: sealed, aad: PURPOSE }).ok()
    }
}

#[cfg(windows)]
mod dpapi {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};
    use windows::core::PCWSTR;

    /// Ties the blob to this use: a program that calls DPAPI on it without these bytes gets nothing.
    const ENTROPY: &[u8] = b"HorizonMods vault secret";

    fn blob(bytes: &[u8]) -> std::io::Result<CRYPT_INTEGER_BLOB> {
        let len = u32::try_from(bytes.len()).map_err(|_| std::io::Error::other("the secret is too large"))?;
        Ok(CRYPT_INTEGER_BLOB { cbData: len, pbData: bytes.as_ptr().cast_mut() })
    }

    /// Copies a blob DPAPI allocated, then frees it; `wipe` zeroes it first (it held the secret itself).
    fn take(out: CRYPT_INTEGER_BLOB, wipe: bool) -> Vec<u8> {
        if out.pbData.is_null() {
            return Vec::new();
        }
        let len = out.cbData as usize;
        // SAFETY: DPAPI returned `len` bytes at `pbData`, allocated with LocalAlloc; they are read, zeroed and freed once, here.
        unsafe {
            let bytes = std::slice::from_raw_parts(out.pbData, len).to_vec();
            if wipe {
                std::ptr::write_bytes(out.pbData, 0, len);
            }
            let _ = LocalFree(Some(HLOCAL(out.pbData.cast())));
            bytes
        }
    }

    /// Sealed for the current Windows user; no prompt is ever shown.
    pub(super) fn protect(data: &[u8]) -> std::io::Result<Vec<u8>> {
        let (input, entropy) = (blob(data)?, blob(ENTROPY)?);
        let mut out = CRYPT_INTEGER_BLOB::default();
        // SAFETY: `input` and `entropy` point at slices that live for the call; `out` is filled by DPAPI and handed to `take`.
        unsafe { CryptProtectData(&input, PCWSTR::null(), Some(&raw const entropy), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)? };
        Ok(take(out, false))
    }

    pub(super) fn unprotect(data: &[u8]) -> std::io::Result<Vec<u8>> {
        let (input, entropy) = (blob(data)?, blob(ENTROPY)?);
        let mut out = CRYPT_INTEGER_BLOB::default();
        // SAFETY: as in `protect`.
        unsafe { CryptUnprotectData(&input, None, Some(&raw const entropy), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)? };
        Ok(take(out, true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_comes_back_and_is_not_stored_as_it_is_on_windows() {
        let stored = seal("tok-123.abc", None).unwrap();
        assert_eq!(open(&stored, None).unwrap(), Opened::Current("tok-123.abc".into()));
        if cfg!(windows) {
            assert!(stored.starts_with("dpapi:") && !stored.contains("tok-123"), "{stored}");
            // the blob is bound to this user and this use: a damaged one is refused, never read as plain text
            let mut damaged = stored.clone();
            damaged.truncate(stored.len() - 8);
            damaged.push_str("AAAAAAA=");
            assert!(open(&damaged, None).is_err());
        } else {
            assert_eq!(stored, "plain:tok-123.abc");
        }
    }

    #[test]
    fn a_token_an_older_version_stored_in_plain_text_is_legacy() {
        assert_eq!(open("eyJhbGciOi.x.y", None).unwrap(), Opened::Legacy("eyJhbGciOi.x.y".into()));
    }

    #[cfg(not(windows))]
    #[test]
    fn with_a_key_the_value_is_sealed_and_only_that_key_opens_it() {
        let (key, other) = (SealKey([7; 32]), SealKey([8; 32]));
        let stored = seal("tok-123.abc", Some(&key)).unwrap();
        assert!(stored.starts_with("keyring:") && !stored.contains("tok-123") && needs_key(&stored), "{stored}");
        assert_ne!(stored, seal("tok-123.abc", Some(&key)).unwrap(), "a nonce is never used twice");
        assert_eq!(open(&stored, Some(&key)).unwrap(), Opened::Current("tok-123.abc".into()));
        assert!(open(&stored, Some(&other)).is_err() && open(&stored, None).is_err());
        for bad in ["keyring:", "keyring:AAAA", "keyring:not base64", &format!("{}AAAA", &stored[..stored.len() - 4])] {
            assert!(open(bad, Some(&key)).is_err(), "{bad} is refused, never read as plain text");
        }
        // kept in plain text before there was a password store: sealed as soon as there is one
        assert_eq!(open("plain:tok", Some(&key)).unwrap(), Opened::Legacy("tok".into()));
        assert_eq!(format!("{key:?}"), "SealKey(..)");
    }
}
