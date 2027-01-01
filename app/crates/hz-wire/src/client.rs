use crate::{Result, WireError};
use std::io::Read;
use std::time::Duration;

pub struct HttpResponse {
    pub status: u16,
    /// How long the server says the body is, when it does.
    pub length: Option<u64>,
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

const WRONG_DATE: &str = "The secure connection was refused because of the date. Check that this computer's date and time are right, then try again.";
const OPENED: &str = "The connection was not private, so HorizonMods refused it. Something on the way opens secure connections, such as a security program on this computer, or the sign-in page or filter of a hotel, school or company network. Let HorizonMods through there, or use another network.";

/// When no secure connection came about because of the other side's certificate: what the person can do about it. Their internet
/// works, so being told to check it helps nobody. reqwest gives the cause only as text.
pub fn not_secure(e: &reqwest::Error) -> Option<&'static str> {
    let all = format!("{e:?}");
    let (_, why) = all.split_once("InvalidCertificate(")?;
    Some(if ["Expired", "NotValidYet"].iter().any(|w| why.starts_with(w)) { WRONG_DATE } else { OPENED })
}

const STALL: Duration = Duration::from_secs(30);
/// How long a server may take to begin its answer, redirects included.
const ANSWER: Duration = Duration::from_secs(60);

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
    answer: Duration,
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
        Ok(Self { inner, answer: ANSWER })
    }
}

impl HttpClient for ReqwestClient {
    fn get(&self, url: &str, range_from: u64) -> Result<HttpResponse> {
        let mut req = self.inner.get(url);
        if range_from > 0 {
            req = req.header(reqwest::header::RANGE, format!("bytes={range_from}-"));
        }
        // sent on its own thread, as the client has no limit for a server that takes the connection and then says nothing
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let _ = tx.send(req.send());
        });
        let resp = rx.recv_timeout(self.answer).map_err(|_| WireError::Network("the server did not answer".into()))?.map_err(|e| match not_secure(&e) {
            Some(why) => WireError::NotSecure(why),
            None => WireError::Network(e.without_url().to_string()),
        })?;
        // only seconds: the servers a pack comes from do not send the other form, a date
        let wait = resp.headers().get(reqwest::header::RETRY_AFTER).and_then(|v| v.to_str().ok()?.trim().parse().ok());
        if let (429 | 503, Some(seconds)) = (resp.status().as_u16(), wait) {
            return Err(WireError::Busy(Duration::from_secs(seconds)));
        }
        Ok(HttpResponse { status: resp.status().as_u16(), length: resp.content_length(), body: Box::new(Watched::new(resp)) })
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

    #[test]
    fn a_server_that_takes_the_connection_and_says_nothing_ends_the_attempt() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = ReqwestClient::new().unwrap();
        client.answer = Duration::from_millis(200);
        let got = client.get(&format!("http://{}/pack", server.local_addr().unwrap()), 0);
        assert!(matches!(got, Err(WireError::Network(_))));
    }
}
