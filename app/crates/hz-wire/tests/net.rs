use hz_kernel::Progress;
use hz_wire::*;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Behaviour {
    /// Answer the first N requests with 503.
    fail_first: usize,
    /// Until then, every request is answered with 429 and a second to wait.
    busy_until: Option<Instant>,
    /// On the first successful request, drop the connection after this many body bytes.
    cut_after: Option<usize>,
    ignore_range: bool,
    /// Stall (slow trickle) so pause/cancel can be observed.
    slow: bool,
}

struct Server {
    url: String,
    ranges: Arc<Mutex<Vec<u64>>>,
}

fn payload(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 31 % 251) as u8).collect()
}

fn serve(data: Vec<u8>, b: Behaviour) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/f.hzpack", listener.local_addr().unwrap());
    let ranges = Arc::new(Mutex::new(Vec::new()));
    let (r2, seen, cut_used) = (Arc::clone(&ranges), Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let b = Arc::new(b);
    std::thread::spawn(move || {
        for conn in listener.incoming().flatten() {
            let (data, b, r2, seen, cut_used) = (data.clone(), Arc::clone(&b), Arc::clone(&r2), Arc::clone(&seen), Arc::clone(&cut_used));
            std::thread::spawn(move || handle(conn, &data, &b, &r2, &seen, &cut_used));
        }
    });
    Server { url, ranges }
}

fn handle(mut c: TcpStream, data: &[u8], b: &Behaviour, ranges: &Mutex<Vec<u64>>, seen: &AtomicUsize, cut_used: &AtomicUsize) {
    let mut req = Vec::new();
    let mut buf = [0u8; 1024];
    while !req.windows(4).any(|w| w == b"\r\n\r\n") {
        match c.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => req.extend_from_slice(&buf[..n]),
        }
    }
    let text = String::from_utf8_lossy(&req).to_lowercase();
    let from: u64 = text
        .lines()
        .find_map(|l| l.strip_prefix("range: bytes="))
        .and_then(|r| r.trim_end_matches('-').parse().ok())
        .unwrap_or(0);
    ranges.lock().unwrap().push(from);
    if seen.fetch_add(1, Ordering::SeqCst) < b.fail_first {
        let _ = c.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    }
    if b.busy_until.is_some_and(|t| Instant::now() < t) {
        let _ = c.write_all(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    }
    let (status, start) = if from > 0 && !b.ignore_range { ("206 Partial Content", from as usize) } else { ("200 OK", 0) };
    let body = &data[start..];
    let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    let _ = c.write_all(head.as_bytes());
    let limit = match b.cut_after {
        Some(n) if cut_used.fetch_add(1, Ordering::SeqCst) == 0 => n.min(body.len()),
        _ => body.len(),
    };
    for chunk in body[..limit].chunks(if b.slow { 1024 } else { 16 * 1024 }) {
        if c.write_all(chunk).is_err() {
            return;
        }
        if b.slow {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn spec(server: &Server, dir: &std::path::Path, data: &[u8]) -> Spec {
    Spec { url: server.url.clone(), dest: dir.join("out/f.hzpack"), size: data.len() as u64, sha256: hex::encode(Sha256::digest(data)) }
}

fn fast() -> Config {
    Config { max_retries: 4, backoff_base: Duration::from_millis(1), backoff_cap: Duration::from_millis(5), bytes_per_sec: None }
}

fn client() -> ReqwestClient {
    ReqwestClient::new().unwrap()
}

#[test]
fn downloads_and_verifies() {
    let data = payload(200_000);
    let srv = serve(data.clone(), Behaviour::default());
    let dir = tempfile::tempdir().unwrap();
    let s = spec(&srv, dir.path(), &data);
    let last = Mutex::new(None);
    let out = fetch(&client(), &s, &fast(), &Control::default(), &|p| *last.lock().unwrap() = Some(p)).unwrap();
    assert_eq!(out, Outcome::Done);
    assert_eq!(std::fs::read(&s.dest).unwrap(), data);
    assert_eq!(last.lock().unwrap().unwrap(), Progress { done: 200_000, total: 200_000 });
    assert!(!dir.path().join("out/f.hzpack.part").exists());
}

#[test]
fn retries_after_server_errors() {
    let data = payload(10_000);
    let srv = serve(data.clone(), Behaviour { fail_first: 2, ..Default::default() });
    let dir = tempfile::tempdir().unwrap();
    fetch(&client(), &spec(&srv, dir.path(), &data), &fast(), &Control::default(), &|_| {}).unwrap();
    assert_eq!(srv.ranges.lock().unwrap().len(), 3);
}

#[test]
fn a_busy_server_is_asked_again_when_it_says_so() {
    let data = payload(5_000);
    let srv = serve(data.clone(), Behaviour { busy_until: Some(Instant::now() + Duration::from_millis(900)), ..Default::default() });
    let dir = tempfile::tempdir().unwrap();
    let s = spec(&srv, dir.path(), &data);
    assert_eq!(fetch(&client(), &s, &fast(), &Control::default(), &|_| {}).unwrap(), Outcome::Done);
    assert_eq!(srv.ranges.lock().unwrap().len(), 2, "not asked in between");
}

#[test]
fn gives_up_after_max_retries() {
    let data = payload(100);
    let srv = serve(data.clone(), Behaviour { fail_first: 100, ..Default::default() });
    let dir = tempfile::tempdir().unwrap();
    let err = fetch(&client(), &spec(&srv, dir.path(), &data), &fast(), &Control::default(), &|_| {}).unwrap_err();
    assert!(matches!(err, WireError::Status(503)));
    assert_eq!(srv.ranges.lock().unwrap().len(), 5);
}

#[test]
fn resumes_with_range_after_dropped_connection() {
    let data = payload(300_000);
    let srv = serve(data.clone(), Behaviour { cut_after: Some(100_000), ..Default::default() });
    let dir = tempfile::tempdir().unwrap();
    let s = spec(&srv, dir.path(), &data);
    fetch(&client(), &s, &fast(), &Control::default(), &|_| {}).unwrap();
    assert_eq!(std::fs::read(&s.dest).unwrap(), data);
    let r = srv.ranges.lock().unwrap().clone();
    assert_eq!(r.len(), 2);
    assert!(r[1] > 0 && r[1] <= 100_000, "second request resumed from {}", r[1]);
}

#[test]
fn restarts_when_server_ignores_range() {
    let data = payload(50_000);
    let srv = serve(data.clone(), Behaviour { cut_after: Some(20_000), ignore_range: true, ..Default::default() });
    let dir = tempfile::tempdir().unwrap();
    let s = spec(&srv, dir.path(), &data);
    fetch(&client(), &s, &fast(), &Control::default(), &|_| {}).unwrap();
    assert_eq!(std::fs::read(&s.dest).unwrap(), data);
}

#[test]
fn rejects_wrong_hash_and_wrong_size_without_publishing() {
    let data = payload(5_000);
    let srv = serve(data.clone(), Behaviour::default());
    let dir = tempfile::tempdir().unwrap();
    let mut s = spec(&srv, dir.path(), &data);
    s.sha256 = "0".repeat(64);
    assert!(matches!(fetch(&client(), &s, &fast(), &Control::default(), &|_| {}), Err(WireError::HashMismatch)));
    assert!(!s.dest.exists() && !dir.path().join("out/f.hzpack.part").exists());

    let mut s = spec(&srv, dir.path(), &data);
    s.size = 4_000;
    assert!(matches!(fetch(&client(), &s, &fast(), &Control::default(), &|_| {}), Err(WireError::SizeMismatch { .. })));
    assert!(!s.dest.exists());

    s.sha256 = "zz".into();
    assert!(matches!(fetch(&client(), &s, &fast(), &Control::default(), &|_| {}), Err(WireError::Invalid(_))));
}

#[test]
fn bandwidth_limit_slows_the_transfer() {
    let data = payload(40_000);
    let srv = serve(data.clone(), Behaviour::default());
    let dir = tempfile::tempdir().unwrap();
    let cfg = Config { bytes_per_sec: Some(100_000), ..fast() };
    let t = Instant::now();
    fetch(&client(), &spec(&srv, dir.path(), &data), &cfg, &Control::default(), &|_| {}).unwrap();
    assert!(t.elapsed() >= Duration::from_millis(350), "took {:?}", t.elapsed());
}

fn wait_state(q: &Queue, id: TransferId, want: TransferState) {
    let t = Instant::now();
    while q.status(id).unwrap().state != want {
        assert!(t.elapsed() < Duration::from_secs(10), "stuck in {:?}, wanted {want:?}", q.status(id));
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn queue_pause_resume_and_events() {
    let data = payload(200_000);
    let srv = serve(data.clone(), Behaviour { slow: true, ..Default::default() });
    let dir = tempfile::tempdir().unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    let e2 = Arc::clone(&events);
    let q = Queue::new(Arc::new(client()), fast(), 1, move |e| e2.lock().unwrap().push(e));
    let id = q.submit(spec(&srv, dir.path(), &data));
    wait_state(&q, id, TransferState::Running);
    // Pause only once some bytes arrived; a fixed sleep paused too early on a slow CI machine.
    let t = Instant::now();
    while q.status(id).unwrap().done == 0 {
        assert!(t.elapsed() < Duration::from_secs(10), "no bytes arrived");
        std::thread::sleep(Duration::from_millis(5));
    }
    q.pause(id);
    wait_state(&q, id, TransferState::Paused);
    let at = q.status(id).unwrap().done;
    assert!(at > 0 && at < 200_000);
    q.resume(id);
    let st = q.wait(id).unwrap();
    assert_eq!(st.state, TransferState::Done);
    assert_eq!(std::fs::read(dir.path().join("out/f.hzpack")).unwrap(), data);
    assert!(srv.ranges.lock().unwrap().iter().any(|r| *r > 0), "resume used a Range request");
    assert!(events.lock().unwrap().iter().any(|e| e.status.state == TransferState::Paused));
}

#[test]
fn queue_limits_concurrency_and_cancels() {
    let data = payload(100_000);
    let srv = serve(data.clone(), Behaviour { slow: true, ..Default::default() });
    let dir = tempfile::tempdir().unwrap();
    let q = Queue::new(Arc::new(client()), fast(), 1, |_| {});
    let mk = |n: &str| Spec { dest: dir.path().join(n), ..spec(&srv, dir.path(), &data) };
    let (a, b) = (q.submit(mk("a.hzpack")), q.submit(mk("b.hzpack")));
    wait_state(&q, a, TransferState::Running);
    assert_eq!(q.status(b).unwrap().state, TransferState::Queued, "second waits for the single slot");
    q.cancel(a);
    assert_eq!(q.wait(a).unwrap().state, TransferState::Cancelled);
    assert!(!dir.path().join("a.hzpack").exists() && !dir.path().join("a.hzpack.part").exists());
    q.cancel(b);
    assert_eq!(q.wait(b).unwrap().state, TransferState::Cancelled);
}

#[test]
fn queue_reports_failure() {
    let data = payload(100);
    let srv = serve(data.clone(), Behaviour { fail_first: 100, ..Default::default() });
    let dir = tempfile::tempdir().unwrap();
    let q = Queue::new(Arc::new(client()), Config { max_retries: 0, ..fast() }, 2, |_| {});
    let id = q.submit(spec(&srv, dir.path(), &data));
    let st = q.wait(id).unwrap();
    assert_eq!(st.state, TransferState::Failed);
    assert!(st.error.unwrap().contains("503"));
}

/// Answers each request with what the function gives for it: status, stated length, body. None: the line is down.
struct Plays<F>(F, AtomicUsize);

impl<F: Fn(usize, usize) -> Option<(u16, u64, Vec<u8>)> + Send + Sync> HttpClient for Plays<F> {
    fn get(&self, _: &str, from: u64) -> Result<HttpResponse> {
        let (status, length, body) = (self.0)(self.1.fetch_add(1, Ordering::SeqCst), from as usize).ok_or_else(|| WireError::Network("down".into()))?;
        Ok(HttpResponse { status, length: Some(length), body: Box::new(std::io::Cursor::new(body)) })
    }
}

fn plain_spec(dir: &std::path::Path, data: &[u8]) -> Spec {
    Spec { url: "https://x.example/f".into(), dest: dir.join("f.hzpack"), size: data.len() as u64, sha256: hex::encode(Sha256::digest(data)) }
}

#[test]
fn another_page_in_place_of_the_file_costs_nothing_that_is_here_already() {
    let data = payload(100_000);
    for have in [0, 90_000] {
        for page in [b"<html>back soon</html>".to_vec(), vec![b' '; 200_000]] {
            if have == 0 && page.len() > data.len() {
                continue; // refused as the wrong size
            }
            let dir = tempfile::tempdir().unwrap();
            let s = plain_spec(dir.path(), &data);
            if have > 0 {
                std::fs::write(dir.path().join("f.hzpack.part"), &data[..have]).unwrap();
            }
            let client = Plays(|n, from| Some(if n == 0 { (200, page.len() as u64, page.clone()) } else { assert_eq!(from, have); (if from > 0 { 206 } else { 200 }, (data.len() - from) as u64, data[from..].to_vec()) }), AtomicUsize::new(0));
            fetch(&client, &s, &fast(), &Control::default(), &|_| {}).unwrap();
            assert_eq!(std::fs::read(&s.dest).unwrap(), data);
        }
    }
}

#[test]
fn a_line_that_drops_often_but_gets_further_each_time_finishes() {
    let data = payload(100_000);
    let dir = tempfile::tempdir().unwrap();
    let s = plain_spec(dir.path(), &data);
    let client = Plays(|_, from| Some((if from > 0 { 206 } else { 200 }, (data.len() - from) as u64, data[from..data.len().min(from + 5_000)].to_vec())), AtomicUsize::new(0));
    fetch(&client, &s, &fast(), &Control::default(), &|_| {}).unwrap();
    assert_eq!(std::fs::read(&s.dest).unwrap(), data);
}

#[test]
fn pausing_while_the_line_is_down_pauses_at_once() {
    let data = payload(100);
    let dir = tempfile::tempdir().unwrap();
    let q = Queue::new(Arc::new(Plays(|_, _| None, AtomicUsize::new(0))), Config { backoff_base: Duration::from_secs(60), backoff_cap: Duration::from_secs(60), ..fast() }, 1, |_| {});
    let id = q.submit(plain_spec(dir.path(), &data));
    wait_state(&q, id, TransferState::Running);
    std::thread::sleep(Duration::from_millis(50));
    q.pause(id);
    wait_state(&q, id, TransferState::Paused);
    q.resume(id);
    wait_state(&q, id, TransferState::Running);
    q.cancel(id);
    wait_state(&q, id, TransferState::Cancelled);
}

#[test]
fn a_lost_connection_is_said_without_the_address_of_the_file() {
    let err = client().get("http://127.0.0.1:9/v1/depot/secret", 0).err().unwrap().to_string();
    assert!(err.contains("Check your internet connection") && !err.contains("secret"), "{err}");
}

struct Refuses(u16);

impl hz_wire::HttpClient for Refuses {
    fn get(&self, _: &str, _: u64) -> hz_wire::Result<hz_wire::HttpResponse> {
        Ok(hz_wire::HttpResponse { status: self.0, length: None, body: Box::new(std::io::empty()) })
    }
}

#[test]
fn a_withdrawn_file_leaves_nothing_behind_and_an_expired_link_keeps_the_part() {
    for (status, stays, words) in [(410, false, "no longer offered"), (404, false, "no longer offered"), (403, true, "link has run out")] {
        let dir = tempfile::tempdir().unwrap();
        let s = Spec { url: "https://x.example/f".into(), dest: dir.path().join("f.hzpack"), size: 100, sha256: "0".repeat(64) };
        let part = dir.path().join("f.hzpack.part");
        std::fs::write(&part, b"half").unwrap();
        let err = fetch(&Refuses(status), &s, &fast(), &Control::default(), &|_| {}).unwrap_err();
        assert!(err.to_string().contains(words), "{err}");
        assert_eq!(part.exists(), stays, "{status}");
    }
}

/// Recorded starts of secure connections, each with one certificate: run out, not valid yet, and made by somebody unknown.
#[test]
fn a_certificate_that_is_not_accepted_ends_the_download_at_once_and_says_what_to_do() {
    for (answer, word) in [(&include_bytes!("tls/past.bin")[..], "date and time"), (include_bytes!("tls/future.bin"), "date and time"), (include_bytes!("tls/stranger.bin"), "security program")] {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("https://{}/f.hzpack", server.local_addr().unwrap());
        let asked = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&asked);
        std::thread::spawn(move || {
            for mut c in server.incoming().flatten() {
                count.fetch_add(1, Ordering::SeqCst);
                let _ = c.read(&mut [0; 4096]).and_then(|_| c.write_all(answer)).and_then(|()| c.read(&mut [0; 64]));
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let spec = Spec { url, dest: dir.path().join("f.hzpack"), size: 5, sha256: "a".repeat(64) };
        let e = fetch(&ReqwestClient::new().unwrap(), &spec, &Config::default(), &Control::default(), &|_| ()).unwrap_err();
        assert!(matches!(e, WireError::NotSecure(_)) && e.to_string().contains(word), "{e}");
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }
}
