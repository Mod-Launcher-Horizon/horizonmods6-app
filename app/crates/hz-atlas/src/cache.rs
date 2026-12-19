//! Disk cache of the last verified Atlas. Stale data stays usable offline.
use crate::model::Atlas;
use crate::verify::Verifier;
use hz_kernel::{AppError, Clock, ErrorCode};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

pub const STALE_AFTER_SECS: i64 = 24 * 60 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freshness {
    Fresh,
    Stale,
}

#[derive(Serialize, Deserialize)]
struct Record {
    fetched_at: i64,
    raw: String,
}

#[derive(Debug)]
pub struct CachedAtlas {
    pub atlas: Atlas,
    pub freshness: Freshness,
}

fn freshness(fetched_at: i64, now: i64) -> Freshness {
    // A clock that went backwards counts as fresh rather than hiding the cache.
    if now - fetched_at > STALE_AFTER_SECS { Freshness::Stale } else { Freshness::Fresh }
}

/// Verifies `raw` before it is written, so the cache never holds an unverified document.
pub fn store(path: &Path, raw: &str, verifier: &Verifier, clock: &dyn Clock) -> Result<Atlas, AppError> {
    let atlas = verifier.verify(raw)?;
    let json = serde_json::to_string(&Record { fetched_at: clock.now_unix(), raw: raw.to_owned() })
        .map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, json)?;
    fs::rename(&tmp, path)?;
    Ok(atlas)
}

/// Re-verifies on every load: the file on disk is not trusted.
pub fn load(path: &Path, verifier: &Verifier, clock: &dyn Clock) -> Result<Option<CachedAtlas>, AppError> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let rec: Record = serde_json::from_str(&text).map_err(|e| AppError::new(ErrorCode::Invalid, e.to_string()))?;
    let atlas = verifier.verify(&rec.raw)?;
    Ok(Some(CachedAtlas { atlas, freshness: freshness(rec.fetched_at, clock.now_unix()) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verify::tests::{atlas_json, sign};
    use ed25519_dalek::SigningKey;
    use std::sync::atomic::{AtomicI64, Ordering};

    struct Fake(AtomicI64);
    impl Clock for Fake {
        fn now_unix(&self) -> i64 {
            self.0.load(Ordering::SeqCst)
        }
    }

    fn verifier() -> Verifier {
        Verifier::new(&[("k1", SigningKey::from_bytes(&[1; 32]).verifying_key().to_bytes())]).unwrap()
    }

    #[test]
    fn store_load_and_staleness() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("atlas.json");
        let clock = Fake(AtomicI64::new(1_000_000));
        assert!(load(&path, &verifier(), &clock).unwrap().is_none());

        store(&path, &sign(&atlas_json(), [1; 32], "k1"), &verifier(), &clock).unwrap();
        let hit = load(&path, &verifier(), &clock).unwrap().unwrap();
        assert_eq!(hit.freshness, Freshness::Fresh);

        clock.0.store(1_000_000 + STALE_AFTER_SECS + 1, Ordering::SeqCst);
        let hit = load(&path, &verifier(), &clock).unwrap().unwrap();
        assert_eq!((hit.freshness, hit.atlas.builds.len()), (Freshness::Stale, 2));
    }

    #[test]
    fn refuses_to_store_unverified_and_detects_disk_tampering() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("atlas.json");
        let clock = Fake(AtomicI64::new(5));
        assert!(store(&path, &sign(&atlas_json(), [9; 32], "k1"), &verifier(), &clock).is_err());
        assert!(!path.exists());

        store(&path, &sign(&atlas_json(), [1; 32], "k1"), &verifier(), &clock).unwrap();
        let text = fs::read_to_string(&path).unwrap().replace("b1", "bX");
        fs::write(&path, text).unwrap();
        assert_eq!(load(&path, &verifier(), &clock).unwrap_err().code, ErrorCode::Signature);
    }
}
