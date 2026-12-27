use crate::fetch::part_path;
use crate::{Config, Control, HttpClient, Outcome, Spec, WireError, fetch};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;

pub type TransferId = u64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferState {
    Queued,
    Running,
    Paused,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferStatus {
    pub state: TransferState,
    pub done: u64,
    pub total: u64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub id: TransferId,
    pub status: TransferStatus,
}

struct Job {
    spec: Spec,
    ctl: Arc<Control>,
    status: TransferStatus,
}

#[derive(Default)]
struct Inner {
    jobs: HashMap<TransferId, Job>,
    waiting: VecDeque<TransferId>,
    next_id: TransferId,
    shutdown: bool,
}

struct Shared {
    inner: Mutex<Inner>,
    cv: Condvar,
    client: Arc<dyn HttpClient>,
    cfg: Config,
    sink: Box<dyn Fn(Event) + Send + Sync>,
}

impl Shared {
    // A poisoned lock only means another worker panicked; the data is still consistent enough to go on.
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn set(&self, g: &mut Inner, id: TransferId, f: impl FnOnce(&mut TransferStatus)) {
        if let Some(job) = g.jobs.get_mut(&id) {
            f(&mut job.status);
            (self.sink)(Event { id, status: job.status.clone() });
        }
    }
}

/// Download queue with a fixed number of worker threads (the concurrency limit).
pub struct Queue {
    shared: Arc<Shared>,
    workers: Vec<JoinHandle<()>>,
}

impl Queue {
    pub fn new(client: Arc<dyn HttpClient>, cfg: Config, concurrency: usize, sink: impl Fn(Event) + Send + Sync + 'static) -> Self {
        let shared = Arc::new(Shared { inner: Mutex::default(), cv: Condvar::new(), client, cfg, sink: Box::new(sink) });
        let workers = (0..concurrency.max(1))
            .map(|_| {
                let s = Arc::clone(&shared);
                std::thread::spawn(move || worker(&s))
            })
            .collect();
        Self { shared, workers }
    }

    pub fn submit(&self, spec: Spec) -> TransferId {
        let mut g = self.shared.lock();
        let id = g.next_id;
        g.next_id += 1;
        let status = TransferStatus { state: TransferState::Queued, done: 0, total: spec.size, error: None };
        g.jobs.insert(id, Job { spec, ctl: Arc::new(Control::default()), status });
        g.waiting.push_back(id);
        self.shared.set(&mut g, id, |_| {});
        self.shared.cv.notify_one();
        id
    }

    pub fn status(&self, id: TransferId) -> Option<TransferStatus> {
        self.shared.lock().jobs.get(&id).map(|j| j.status.clone())
    }

    pub fn pause(&self, id: TransferId) {
        let mut g = self.shared.lock();
        let Some(job) = g.jobs.get(&id) else { return };
        match job.status.state {
            TransferState::Running => job.ctl.pause(), // the worker reports Paused when it notices
            TransferState::Queued => {
                g.waiting.retain(|w| *w != id);
                self.shared.set(&mut g, id, |s| s.state = TransferState::Paused);
            }
            _ => {}
        }
    }

    pub fn resume(&self, id: TransferId) {
        let mut g = self.shared.lock();
        let Some(job) = g.jobs.get(&id) else { return };
        job.ctl.resume();
        if job.status.state == TransferState::Paused {
            g.waiting.push_back(id);
            self.shared.set(&mut g, id, |s| s.state = TransferState::Queued);
            self.shared.cv.notify_one();
        }
    }

    pub fn cancel(&self, id: TransferId) {
        let mut g = self.shared.lock();
        let Some(job) = g.jobs.get(&id) else { return };
        job.ctl.cancel();
        let (state, dest) = (job.status.state, job.spec.dest.clone());
        if matches!(state, TransferState::Queued | TransferState::Paused) {
            g.waiting.retain(|w| *w != id);
            let _ = std::fs::remove_file(part_path(&dest));
            self.shared.set(&mut g, id, |s| s.state = TransferState::Cancelled);
        }
    }

    /// Blocks until the transfer reaches Done, Failed or Cancelled.
    pub fn wait(&self, id: TransferId) -> Option<TransferStatus> {
        loop {
            let st = self.status(id)?;
            if matches!(st.state, TransferState::Done | TransferState::Failed | TransferState::Cancelled) {
                return Some(st);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Queue {
    fn drop(&mut self) {
        {
            let mut g = self.shared.lock();
            g.shutdown = true;
            // Pausing keeps partial files so the next session resumes them.
            for job in g.jobs.values() {
                job.ctl.pause();
            }
        }
        self.shared.cv.notify_all();
        for w in self.workers.drain(..) {
            let _ = w.join();
        }
    }
}

fn worker(s: &Shared) {
    loop {
        let (id, spec, ctl) = {
            let mut g = s.lock();
            loop {
                if g.shutdown {
                    return;
                }
                if let Some(id) = g.waiting.pop_front() {
                    let Some(job) = g.jobs.get(&id) else { continue };
                    let picked = (id, job.spec.clone(), Arc::clone(&job.ctl));
                    s.set(&mut g, id, |st| st.state = TransferState::Running);
                    break picked;
                }
                g = s.cv.wait(g).unwrap_or_else(|p| p.into_inner());
            }
        };
        let result = fetch(s.client.as_ref(), &spec, &s.cfg, &ctl, &|p| {
            let mut g = s.lock();
            s.set(&mut g, id, |st| {
                st.done = p.done;
                st.total = p.total;
            });
        });
        let mut g = s.lock();
        match result {
            Ok(Outcome::Done) => s.set(&mut g, id, |st| {
                st.state = TransferState::Done;
                st.done = st.total;
            }),
            // resumed after the worker had seen the pause: it goes on, as the person asked last
            Ok(Outcome::Paused) if !ctl.is_paused() && !g.shutdown => {
                g.waiting.push_back(id);
                s.set(&mut g, id, |st| st.state = TransferState::Queued);
            }
            Ok(Outcome::Paused) => s.set(&mut g, id, |st| st.state = TransferState::Paused),
            Err(WireError::Cancelled) => s.set(&mut g, id, |st| st.state = TransferState::Cancelled),
            Err(e) => s.set(&mut g, id, |st| {
                st.state = TransferState::Failed;
                st.error = Some(e.to_string());
            }),
        }
    }
}
