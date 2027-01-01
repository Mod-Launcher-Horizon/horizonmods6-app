use crate::{HttpClient, Result, WireError};
use hz_kernel::Progress;
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Spec {
    pub url: String,
    pub dest: PathBuf,
    /// Expected size in bytes; the download is rejected unless it matches exactly.
    pub size: u64,
    /// Expected SHA-256, lowercase hex.
    pub sha256: String,
}

#[derive(Debug, Clone)]
pub struct Config {
    /// Attempts after the first one.
    pub max_retries: u32,
    pub backoff_base: Duration,
    pub backoff_cap: Duration,
    /// Per-transfer limit.
    pub bytes_per_sec: Option<u64>,
}

impl Default for Config {
    fn default() -> Self {
        // about a minute in all: after waking, a PC needs a while until its network is back
        Self { max_retries: 8, backoff_base: Duration::from_millis(500), backoff_cap: Duration::from_secs(30), bytes_per_sec: None }
    }
}

/// The longest a busy server is waited for at once, whatever it asks.
const BUSY_MAX: Duration = Duration::from_secs(120);

const RUN: u8 = 0;
const PAUSE: u8 = 1;
const CANCEL: u8 = 2;

/// Shared switch a caller flips from another thread.
#[derive(Default)]
pub struct Control(AtomicU8);

impl Control {
    pub fn pause(&self) {
        // Cancel wins over pause.
        let _ = self.0.compare_exchange(RUN, PAUSE, Ordering::SeqCst, Ordering::SeqCst);
    }
    pub fn resume(&self) {
        let _ = self.0.compare_exchange(PAUSE, RUN, Ordering::SeqCst, Ordering::SeqCst);
    }
    pub fn cancel(&self) {
        self.0.store(CANCEL, Ordering::SeqCst);
    }
    pub(crate) fn is_paused(&self) -> bool {
        self.get() == PAUSE
    }
    fn get(&self) -> u8 {
        self.0.load(Ordering::SeqCst)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// The partial file is kept; call `fetch` again to continue from it.
    Paused,
}

/// Exponential backoff with "equal jitter": half fixed, half random (`rand01` in 0..1).
pub fn backoff_delay(attempt: u32, base: Duration, cap: Duration, rand01: f64) -> Duration {
    let exp = base.saturating_mul(1u32 << attempt.min(16)).min(cap);
    exp.mul_f64(0.5 + 0.5 * rand01.clamp(0.0, 1.0))
}

fn rand01() -> f64 {
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
    // xorshift on the clock's nanoseconds is plenty for jitter.
    let mut x = n | 1;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    f64::from(x % 10_000) / 10_000.0
}

pub(crate) fn part_path(dest: &Path) -> PathBuf {
    let mut s = dest.as_os_str().to_owned();
    s.push(".part");
    PathBuf::from(s)
}

fn hash_file(p: &Path) -> Result<String> {
    let mut f = File::open(p)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            return Ok(hex::encode(h.finalize()));
        }
        h.update(&buf[..n]);
    }
}

enum Step {
    Complete,
    Paused,
}

fn attempt(client: &dyn HttpClient, spec: &Spec, cfg: &Config, ctl: &Control, part: &Path, on_progress: &dyn Fn(Progress)) -> Result<Step> {
    let have = fs::metadata(part).map(|m| m.len()).unwrap_or(0);
    if have > spec.size {
        fs::remove_file(part)?;
        return attempt(client, spec, cfg, ctl, part, on_progress);
    }
    if have == spec.size {
        return Ok(Step::Complete);
    }
    let resp = client.get(&spec.url, have)?;
    // Another page in place of the file (a maintenance notice, say) must not overwrite what is here already, or become the start of it.
    let want = if resp.status == 206 { spec.size - have } else { spec.size };
    if matches!(resp.status, 200 | 206) && resp.length.is_some_and(|l| l < want || have > 0 && l != want) {
        return Err(WireError::Network("the server sent something other than the file".into()));
    }
    let mut file = match resp.status {
        206 => OpenOptions::new().append(true).open(part)?,
        // The server ignored Range (or we asked for nothing): start over.
        200 => File::create(part)?,
        416 => {
            fs::remove_file(part)?;
            return Err(WireError::Network("range not satisfiable, restarting".into()));
        }
        s => return Err(WireError::Status(s)),
    };
    let mut done = if resp.status == 206 { have } else { 0 };
    let mut body = resp.body;
    let mut buf = vec![0u8; 32 * 1024];
    let started = Instant::now();
    let start_done = done;
    loop {
        match ctl.get() {
            CANCEL => return Err(WireError::Cancelled),
            PAUSE => return Ok(Step::Paused),
            _ => {}
        }
        let n = body.read(&mut buf).map_err(|e| WireError::Network(e.to_string()))?;
        if n == 0 {
            break;
        }
        if done + n as u64 > spec.size {
            return Err(WireError::SizeMismatch { expected: spec.size, actual: done + n as u64 });
        }
        file.write_all(&buf[..n])?;
        done += n as u64;
        on_progress(Progress { done, total: spec.size });
        if let Some(limit) = cfg.bytes_per_sec.filter(|l| *l > 0) {
            let due = Duration::from_secs_f64((done - start_done) as f64 / limit as f64);
            if let Some(wait) = due.checked_sub(started.elapsed()) {
                std::thread::sleep(wait);
            }
        }
    }
    file.sync_all()?;
    if done < spec.size {
        return Err(WireError::Network(format!("connection closed after {done} of {} bytes", spec.size)));
    }
    Ok(Step::Complete)
}

/// Downloads `spec` into `spec.dest`, resuming from `<dest>.part` and verifying size and SHA-256
/// before the file appears at `dest`. A verified file is never replaced by a failed attempt.
pub fn fetch(client: &dyn HttpClient, spec: &Spec, cfg: &Config, ctl: &Control, on_progress: &dyn Fn(Progress)) -> Result<Outcome> {
    let earlier = fs::metadata(part_path(&spec.dest)).is_ok_and(|m| m.len() > 0);
    match fetch_once(client, spec, cfg, ctl, on_progress) {
        // What an earlier run left can be damaged: without power the disk keeps a file's length but not all that was in it. So
        // the whole file is asked for once before the download fails.
        Err(WireError::HashMismatch) if earlier => fetch_once(client, spec, cfg, ctl, on_progress),
        done => done,
    }
}

fn fetch_once(client: &dyn HttpClient, spec: &Spec, cfg: &Config, ctl: &Control, on_progress: &dyn Fn(Progress)) -> Result<Outcome> {
    if spec.sha256.len() != 64 || !spec.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(WireError::Invalid("sha256 must be 64 hex characters".into()));
    }
    if let Some(dir) = spec.dest.parent() {
        fs::create_dir_all(dir)?;
    }
    let part = part_path(&spec.dest);
    let size_now = || fs::metadata(&part).map_or(0, |m| m.len());
    let mut failures = 0;
    let mut furthest = size_now();
    loop {
        match attempt(client, spec, cfg, ctl, &part, on_progress) {
            Ok(Step::Paused) => return Ok(Outcome::Paused),
            Ok(Step::Complete) => break,
            Err(WireError::Cancelled) => {
                let _ = fs::remove_file(&part);
                return Err(WireError::Cancelled);
            }
            // the person stopped it while the line was down: that is what happened to it, not a failure
            Err(e) if e.retryable() && ctl.get() == PAUSE => return Ok(Outcome::Paused),
            Err(e) if e.retryable() && ctl.get() == CANCEL => {
                let _ = fs::remove_file(&part);
                return Err(WireError::Cancelled);
            }
            Err(e) if e.retryable() && (failures < cfg.max_retries || size_now() > furthest) => {
                // a line that drops often but gets further each time is not one that fails
                if size_now() > furthest {
                    (furthest, failures) = (size_now(), 0);
                }
                let mut wait = backoff_delay(failures, cfg.backoff_base, cfg.backoff_cap, rand01());
                if let WireError::Busy(asked) = e {
                    wait += asked.min(BUSY_MAX); // asking sooner only adds to what it is busy with
                }
                let until = Instant::now() + wait;
                while let Some(left) = until.checked_duration_since(Instant::now()).filter(|_| ctl.get() == RUN) {
                    std::thread::sleep(left.min(Duration::from_millis(100)));
                }
                failures += 1;
                match ctl.get() {
                    PAUSE => return Ok(Outcome::Paused),
                    CANCEL => {
                        let _ = fs::remove_file(&part);
                        return Err(WireError::Cancelled);
                    }
                    _ => {}
                }
            }
            Err(e) => {
                // a withdrawn file never comes back (404, 410); after an expired link (403) the next try goes on from here
                if matches!(e, WireError::SizeMismatch { .. } | WireError::Status(404 | 410)) {
                    let _ = fs::remove_file(&part);
                }
                return Err(e);
            }
        }
    }
    if !hash_file(&part)?.eq_ignore_ascii_case(&spec.sha256) {
        fs::remove_file(&part)?;
        return Err(WireError::HashMismatch);
    }
    fs::rename(&part, &spec.dest)?;
    Ok(Outcome::Done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_is_back_within_half_a_minute_fails_no_download() {
        let c = Config::default();
        let shortest: Duration = (0..c.max_retries).map(|n| backoff_delay(n, c.backoff_base, c.backoff_cap, 0.0)).sum();
        assert!(shortest > Duration::from_secs(30), "{shortest:?}");
    }

    #[test]
    fn backoff_grows_is_capped_and_jittered() {
        let (b, c) = (Duration::from_millis(100), Duration::from_millis(1000));
        assert_eq!(backoff_delay(0, b, c, 1.0), Duration::from_millis(100));
        assert_eq!(backoff_delay(0, b, c, 0.0), Duration::from_millis(50));
        assert_eq!(backoff_delay(2, b, c, 1.0), Duration::from_millis(400));
        assert_eq!(backoff_delay(30, b, c, 1.0), c);
    }
}
