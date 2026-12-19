# hz-wire

Downloader for `.hzpack` files (blocking reqwest + rustls, worker threads; no async runtime).

**API**
- `fetch(client, &Spec{url,dest,size,sha256}, &Config, &Control, on_progress) -> Outcome` : one file. Resumes from `<dest>.part` with `Range`, retries with exponential backoff and equal jitter (`backoff_delay`), optional per-transfer bandwidth cap, verifies exact size and SHA-256 before renaming onto `dest`.
- `Queue::new(client, cfg, concurrency, sink)`: `submit`, `pause`, `resume`, `cancel`, `status`, `wait`; state changes and progress go to the sink as `Event`s.
- `HttpClient` trait (`ReqwestClient` is the real one) so tests can inject fakes.

**Decisions**
- Pause drops the connection and keeps the `.part`; resume reconnects with `Range`, so a paused transfer does not hold a worker slot.
- A server that ignores `Range` (200) makes the download restart from zero; a part larger than expected is discarded.
- Hash/size failures delete the partial file and are never retried; network errors, 408, 429 and 5xx are.
- Dropping the `Queue` pauses everything and keeps partial files.
- Stall detection on an idle body is not implemented (documented shortcut in `client.rs`).
