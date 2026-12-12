use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

impl Progress {
    /// Fraction in 0..=1; an unknown total (0) reports 0 rather than dividing by zero.
    pub fn fraction(&self) -> f64 {
        if self.total == 0 { 0.0 } else { (self.done.min(self.total) as f64) / self.total as f64 }
    }
}

/// Cooperative cancellation; clones share one flag.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// Where long-running work reports to; the shell implements it with IPC events.
pub trait EventSink: Send + Sync {
    fn progress(&self, task: &str, progress: Progress);
    fn log(&self, message: &str);
}

/// Injectable time source so freshness logic is testable.
pub trait Clock: Send + Sync {
    fn now_unix(&self) -> i64;
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now_unix(&self) -> i64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancel_is_shared() {
        let a = CancelToken::new();
        let b = a.clone();
        assert!(!b.is_cancelled());
        a.cancel();
        assert!(b.is_cancelled());
    }

    #[test]
    fn fraction_edges() {
        assert_eq!(Progress { done: 1, total: 0 }.fraction(), 0.0);
        assert_eq!(Progress { done: 5, total: 4 }.fraction(), 1.0);
        assert_eq!(Progress { done: 1, total: 4 }.fraction(), 0.25);
    }

    #[test]
    fn system_clock_is_recent() {
        assert!(SystemClock.now_unix() > 1_700_000_000);
    }
}
