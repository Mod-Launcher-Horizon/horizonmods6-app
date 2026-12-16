use crate::{Result, WireError};
use std::io::Read;
use std::time::Duration;

pub struct HttpResponse {
    pub status: u16,
    pub body: Box<dyn Read + Send>,
}

/// Seam for fakes: GET `url`, asking for bytes from `range_from` on when it is non-zero.
pub trait HttpClient: Send + Sync {
    fn get(&self, url: &str, range_from: u64) -> Result<HttpResponse>;
}

/// Follows up to 10 redirects and never to a plain-http address: a downgrade would let the network swap the file.
fn https_only_redirects() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|a| {
        if a.previous().len() >= 10 {
            a.error("too many redirects")
        } else if a.url().scheme() == "https" {
            a.follow()
        } else {
            a.stop()
        }
    })
}

const STALL: Duration = Duration::from_secs(30);

/// A body read on its own thread, so a server that goes silent ends the attempt after `STALL` instead of blocking it forever.
/// shortcut: the reader thread of a stalled connection lives until the socket closes; fine for a few downloads at a time.
struct Watched {
    rx: std::sync::mpsc::Receiver<std::io::Result<Vec<u8>>>,
    chunk: Vec<u8>,
    pos: usize,
}

impl Watched {
    fn new(mut body: impl Read + Send + 'static) -> Self {
        let (tx, rx) = std::sync::mpsc::sync_channel(4);
        std::thread::spawn(move || {
            loop {
                let mut buf = vec![0u8; 64 * 1024];
                match body.read(&mut buf) {
                    Ok(0) => return,
                    Ok(n) => {
                        buf.truncate(n);
                        if tx.send(Ok(buf)).is_err() {
                            return;
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        return;
                    }
                }
            }
        });
        Self { rx, chunk: Vec::new(), pos: 0 }
    }
}

impl Read for Watched {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if self.pos == self.chunk.len() {
            match self.rx.recv_timeout(STALL) {
                Ok(next) => {
                    self.chunk = next?;
                    self.pos = 0;
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "the server stopped sending data")),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(0),
            }
        }
        let n = out.len().min(self.chunk.len() - self.pos);
        out[..n].copy_from_slice(&self.chunk[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

pub struct ReqwestClient {
    inner: reqwest::blocking::Client,
}

impl ReqwestClient {
    pub fn new() -> Result<Self> {
        let inner = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            // no total limit (big files take long); a body that goes silent is cut off by `Watched`
            .timeout(None)
            .redirect(https_only_redirects())
            .build()
            .map_err(|e| WireError::Network(e.to_string()))?;
        Ok(Self { inner })
    }
}

impl HttpClient for ReqwestClient {
    fn get(&self, url: &str, range_from: u64) -> Result<HttpResponse> {
        let mut req = self.inner.get(url);
        if range_from > 0 {
            req = req.header(reqwest::header::RANGE, format!("bytes={range_from}-"));
        }
        let resp = req.send().map_err(|e| WireError::Network(e.to_string()))?;
        Ok(HttpResponse { status: resp.status().as_u16(), body: Box::new(Watched::new(resp)) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_watched_body_reads_through_in_pieces_and_ends() {
        let data: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let mut got = Vec::new();
        Watched::new(std::io::Cursor::new(data.clone())).read_to_end(&mut got).unwrap();
        assert_eq!(got, data);
    }
}
