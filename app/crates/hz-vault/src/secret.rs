//! Secrets kept in the settings table (the account token). On Windows they are sealed with DPAPI for the signed-in Windows
//! user, so a copy of vault.db (a backup, another account on the PC, a program that reads files) does not carry a usable token.
//! Other systems have no such store here: the value is kept as it is, marked `plain:` so that is plain to see.
use crate::{Result, VaultError};

/// What a stored value turned out to be.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Opened {
    /// Stored the way this build stores secrets.
    Current(String),
    /// Written in plain text by an older version: it is sealed again right away.
    Legacy(String),
}

#[cfg(windows)]
const SEALED: &str = "dpapi:";
/// The passthrough of systems without DPAPI: nothing is protected, and the prefix says so.
const PLAIN: &str = "plain:";

#[cfg(windows)]
pub(crate) fn seal(secret: &str) -> Result<String> {
    use base64::Engine;
    let blob = dpapi::protect(secret.as_bytes()).map_err(|e| VaultError::Invalid(format!("could not protect a secret: {e}")))?;
    Ok(format!("{SEALED}{}", base64::engine::general_purpose::STANDARD.encode(blob)))
}

#[cfg(not(windows))]
pub(crate) fn seal(secret: &str) -> Result<String> {
    Ok(format!("{PLAIN}{secret}"))
}

pub(crate) fn open(stored: &str) -> Result<Opened> {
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
        // on Windows a passthrough value is sealed like any plain one
        Some(s) if cfg!(not(windows)) => Ok(Opened::Current(s.to_owned())),
        Some(s) => Ok(Opened::Legacy(s.to_owned())),
        None => Ok(Opened::Legacy(stored.to_owned())),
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
        let stored = seal("tok-123.abc").unwrap();
        assert_eq!(open(&stored).unwrap(), Opened::Current("tok-123.abc".into()));
        if cfg!(windows) {
            assert!(stored.starts_with("dpapi:") && !stored.contains("tok-123"), "{stored}");
            // the blob is bound to this user and this use: a damaged one is refused, never read as plain text
            let mut damaged = stored.clone();
            damaged.truncate(stored.len() - 8);
            damaged.push_str("AAAAAAA=");
            assert!(open(&damaged).is_err());
        } else {
            assert_eq!(stored, "plain:tok-123.abc");
        }
    }

    #[test]
    fn a_token_an_older_version_stored_in_plain_text_is_legacy() {
        assert_eq!(open("eyJhbGciOi.x.y").unwrap(), Opened::Legacy("eyJhbGciOi.x.y".into()));
    }
}
