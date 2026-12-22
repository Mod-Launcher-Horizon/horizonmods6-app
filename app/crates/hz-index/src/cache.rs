//! Disk cache of the last verified index, with the highest `seq` seen (anti-rollback). Re-verified on every load.
use crate::model::Index;
use crate::time::parse_utc;
use crate::verify::IndexVerifier;
use hz_kernel::{AppError, Clock, ErrorCode};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// Older than this since the last successful refresh: shown, nothing is blocked.
pub const STALE_AFTER_SECS: i64 = 24 * 60 * 60;
/// How far ahead of this PC's clock a new index may be dated. A little skew between clocks is normal; an index dated later
/// would stay valid for longer than its lifetime from now.
pub const MAX_CLOCK_SKEW_SECS: i64 = 10 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexState {
    Fresh,
    /// Not refreshed for a day: informational only.
    Stale,
    /// Past its expiresAt: installed mods keep working, but new installs and updates are blocked until a newer index
    /// arrives (a frozen, outdated index must not be able to hide revocations or offer old releases forever).
    Expired,
}

#[derive(Serialize, Deserialize)]
struct Record {
    fetched_at: i64,
    last_seq: u64,
    raw: String,
}

#[derive(Debug, Clone)]
pub struct CachedIndex {
    pub index: Arc<Index>,
    pub state: IndexState,
    pub fetched_at: i64,
}

fn read_record(path: &Path) -> Result<Option<Record>, AppError> {
    match fs::read_to_string(path) {
        Ok(t) => serde_json::from_str(&t).map(Some).map_err(|e| AppError::new(ErrorCode::Invalid, e.to_string())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// The highest `seq` stored, kept beside the cache in a small file of its own: a cache record that can no longer be read
/// (damaged, cut short) loses its index but not this floor.
fn floor_path(path: &Path) -> PathBuf {
    path.with_extension("seq")
}

fn read_floor(path: &Path) -> Option<u64> {
    fs::read_to_string(floor_path(path)).ok()?.trim().parse().ok()
}

fn replace_file(path: &Path, text: &str) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    fs::write(&tmp, text)?;
    fs::rename(&tmp, path)
}

fn state(index: &Index, fetched_at: i64, now: i64) -> IndexState {
    // verify() already checked that expiresAt parses.
    if parse_utc(&index.expires_at).is_none_or(|exp| now >= exp) {
        IndexState::Expired
    } else if now - fetched_at > STALE_AFTER_SECS {
        IndexState::Stale
    } else {
        IndexState::Fresh
    }
}

/// Verifies `raw` and writes it, unless it would roll back: a lower `seq` than any seen before, or the same `seq` with
/// different content, is refused and the cache keeps what it had. An index dated more than a few minutes ahead of this
/// PC's clock is refused too.
pub fn store(path: &Path, raw: &str, verifier: &IndexVerifier, clock: &dyn Clock) -> Result<Index, AppError> {
    let index = verifier.verify(raw)?;
    // verify() already checked that issuedAt parses.
    if parse_utc(&index.issued_at).is_none_or(|issued| issued > clock.now_unix() + MAX_CLOCK_SKEW_SECS) {
        return Err(AppError::new(ErrorCode::Invalid, "this mod index is dated in the future: check that this PC's date and time are right").with("issuedAt", &index.issued_at));
    }
    // A cache file that is unreadable or no longer verifies only loses its index: the floor is also in a file of its own.
    let prev = read_record(path).ok().flatten();
    let floor = prev.as_ref().map(|p| p.last_seq).max(read_floor(path));
    if let Some(seen) = floor
        && index.seq < seen
    {
        return Err(AppError::new(ErrorCode::Signature, "this mod index is older than one already seen").with("seq", index.seq).with("seen", seen));
    }
    if let Some(prev) = &prev
        && index.seq == prev.last_seq
        && verifier.verify(&prev.raw).is_ok_and(|p| p != index)
    {
        return Err(AppError::new(ErrorCode::Signature, "two different mod indexes with the same seq").with("seq", index.seq));
    }
    let last_seq = floor.map_or(index.seq, |seen| seen.max(index.seq));
    let json = serde_json::to_string(&Record { fetched_at: clock.now_unix(), last_seq, raw: raw.to_owned() }).map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?;
    // The floor first: if this stops in between, the next store still knows the seq.
    replace_file(&floor_path(path), &last_seq.to_string())?;
    replace_file(path, &json)?;
    Ok(index)
}

/// The cached index, verified again (the file on disk is not trusted), with its state at the current time.
pub fn load(path: &Path, verifier: &IndexVerifier, clock: &dyn Clock) -> Result<Option<CachedIndex>, AppError> {
    let Some(rec) = read_record(path)? else { return Ok(None) };
    let index = verifier.verify(&rec.raw)?;
    let state = state(&index, rec.fetched_at, clock.now_unix());
    Ok(Some(CachedIndex { index: Arc::new(index), state, fetched_at: rec.fetched_at }))
}

struct Held {
    /// Time and size of the file it was read from.
    stamp: (SystemTime, u64),
    index: Arc<Index>,
    fetched_at: i64,
}

/// `load`, but the verified index stays in memory and the file is only read (and verified) again after it changed. An index
/// lists every file of every release, so reading it for each question about each mod takes seconds.
#[derive(Default)]
pub struct IndexCache(Mutex<Option<Held>>);

impl IndexCache {
    pub fn load(&self, path: &Path, verifier: &IndexVerifier, clock: &dyn Clock) -> Result<Option<CachedIndex>, AppError> {
        // Held while reading, so that several callers at once do not each read the file.
        let mut held = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let Some(stamp) = fs::metadata(path).ok().and_then(|m| Some((m.modified().ok()?, m.len()))) else {
            *held = None;
            return load(path, verifier, clock);
        };
        if let Some(h) = held.as_ref().filter(|h| h.stamp == stamp) {
            return Ok(Some(CachedIndex { index: Arc::clone(&h.index), state: state(&h.index, h.fetched_at, clock.now_unix()), fetched_at: h.fetched_at }));
        }
        *held = None;
        let loaded = load(path, verifier, clock)?;
        if let Some(c) = &loaded {
            *held = Some(Held { stamp, index: Arc::clone(&c.index), fetched_at: c.fetched_at });
        }
        Ok(loaded)
    }

    /// The next `load` reads the file again. For after `store`: two writes within the file system's clock tick look the same.
    pub fn forget(&self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::parse_utc;
    use crate::verify::tests::{index_json, sign, verifier};
    use std::sync::atomic::{AtomicI64, Ordering};

    struct Fake(AtomicI64);
    impl Clock for Fake {
        fn now_unix(&self) -> i64 {
            self.0.load(Ordering::SeqCst)
        }
    }

    #[test]
    fn states_over_time() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.json");
        let issued = parse_utc("2026-12-17T10:00:00Z").unwrap();
        let clock = Fake(AtomicI64::new(issued));
        assert!(load(&path, &verifier(), &clock).unwrap().is_none());
        store(&path, &sign(&index_json(5), [1; 32], "k1"), &verifier(), &clock).unwrap();
        assert_eq!(load(&path, &verifier(), &clock).unwrap().unwrap().state, IndexState::Fresh);
        clock.0.store(issued + STALE_AFTER_SECS + 1, Ordering::SeqCst);
        assert_eq!(load(&path, &verifier(), &clock).unwrap().unwrap().state, IndexState::Stale);
        clock.0.store(parse_utc("2026-12-31T10:00:00Z").unwrap(), Ordering::SeqCst);
        assert_eq!(load(&path, &verifier(), &clock).unwrap().unwrap().state, IndexState::Expired);
    }

    #[test]
    fn a_loaded_index_stays_in_memory_until_the_file_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.json");
        let clock = Fake(AtomicI64::new(parse_utc("2026-12-18T00:00:00Z").unwrap()));
        let cache = IndexCache::default();
        assert!(cache.load(&path, &verifier(), &clock).unwrap().is_none());
        store(&path, &sign(&index_json(5), [1; 32], "k1"), &verifier(), &clock).unwrap();
        let first = cache.load(&path, &verifier(), &clock).unwrap().unwrap();
        let again = cache.load(&path, &verifier(), &clock).unwrap().unwrap();
        assert!(Arc::ptr_eq(&first.index, &again.index), "the same copy, not read again");

        // the state still follows the clock
        clock.0.store(parse_utc("2026-12-31T10:00:00Z").unwrap(), Ordering::SeqCst);
        assert_eq!(cache.load(&path, &verifier(), &clock).unwrap().unwrap().state, IndexState::Expired);

        store(&path, &sign(&index_json(1234), [1; 32], "k1"), &verifier(), &clock).unwrap();
        cache.forget();
        assert_eq!(cache.load(&path, &verifier(), &clock).unwrap().unwrap().index.seq, 1234);

        // a file changed by something else is verified again, and refused
        let text = fs::read_to_string(&path).unwrap().replace("stolen work", "fine");
        fs::write(&path, text).unwrap();
        assert!(cache.load(&path, &verifier(), &clock).is_err());
        fs::remove_file(&path).unwrap();
        assert!(cache.load(&path, &verifier(), &clock).unwrap().is_none());
    }

    #[test]
    fn refuses_rollback_and_seq_reuse() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.json");
        let clock = Fake(AtomicI64::new(parse_utc("2026-12-18T00:00:00Z").unwrap()));
        store(&path, &sign(&index_json(7), [1; 32], "k1"), &verifier(), &clock).unwrap();
        store(&path, &sign(&index_json(7), [1; 32], "k1"), &verifier(), &clock).unwrap(); // the same index again is fine
        assert_eq!(store(&path, &sign(&index_json(6), [1; 32], "k1"), &verifier(), &clock).unwrap_err().code, ErrorCode::Signature);
        let mut other = index_json(7);
        other["mods"] = serde_json::json!([]);
        assert_eq!(store(&path, &sign(&other, [1; 32], "k1"), &verifier(), &clock).unwrap_err().code, ErrorCode::Signature);
        assert_eq!(load(&path, &verifier(), &clock).unwrap().unwrap().index.mods.len(), 2);
        store(&path, &sign(&index_json(8), [1; 32], "k1"), &verifier(), &clock).unwrap();
        assert_eq!(load(&path, &verifier(), &clock).unwrap().unwrap().index.seq, 8);
    }

    #[test]
    fn refuses_unverified_and_detects_tampering_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.json");
        let clock = Fake(AtomicI64::new(parse_utc("2026-12-17T10:00:00Z").unwrap()));
        assert!(store(&path, &sign(&index_json(1), [9; 32], "k1"), &verifier(), &clock).is_err());
        assert!(!path.exists());
        store(&path, &sign(&index_json(1), [1; 32], "k1"), &verifier(), &clock).unwrap();
        let text = fs::read_to_string(&path).unwrap().replace("stolen work", "fine");
        fs::write(&path, text).unwrap();
        assert_eq!(load(&path, &verifier(), &clock).unwrap_err().code, ErrorCode::Signature);
    }

    #[test]
    fn a_damaged_cache_record_does_not_reset_the_seq_floor() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.json");
        let clock = Fake(AtomicI64::new(parse_utc("2026-12-18T00:00:00Z").unwrap()));
        store(&path, &sign(&index_json(7), [1; 32], "k1"), &verifier(), &clock).unwrap();
        fs::write(&path, "{ cut sho").unwrap();
        assert_eq!(store(&path, &sign(&index_json(6), [1; 32], "k1"), &verifier(), &clock).unwrap_err().code, ErrorCode::Signature);
        fs::remove_file(&path).unwrap();
        assert_eq!(store(&path, &sign(&index_json(6), [1; 32], "k1"), &verifier(), &clock).unwrap_err().code, ErrorCode::Signature, "no record at all");
        store(&path, &sign(&index_json(7), [1; 32], "k1"), &verifier(), &clock).unwrap();
        store(&path, &sign(&index_json(8), [1; 32], "k1"), &verifier(), &clock).unwrap();
        assert_eq!(read_floor(&path), Some(8));
        assert_eq!(load(&path, &verifier(), &clock).unwrap().unwrap().index.seq, 8);
    }

    #[test]
    fn an_index_dated_in_the_future_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("index.json");
        let issued = parse_utc("2026-12-17T10:00:00Z").unwrap();
        let clock = Fake(AtomicI64::new(issued - MAX_CLOCK_SKEW_SECS - 1));
        let err = store(&path, &sign(&index_json(1), [1; 32], "k1"), &verifier(), &clock).unwrap_err();
        assert!(err.code == ErrorCode::Invalid && err.message.contains("dated in the future"), "{err:?}");
        assert!(!path.exists() && read_floor(&path).is_none(), "nothing is stored");
        clock.0.store(issued - MAX_CLOCK_SKEW_SECS, Ordering::SeqCst);
        store(&path, &sign(&index_json(1), [1; 32], "k1"), &verifier(), &clock).unwrap();
    }
}
