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

pub struct ReqwestClient {
    inner: reqwest::blocking::Client,
}

impl ReqwestClient {
    pub fn new() -> Result<Self> {
        let inner = reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            // shortcut: no stall detection on an idle body; add a watchdog if users report hangs.
            .timeout(None)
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
        Ok(HttpResponse { status: resp.status().as_u16(), body: Box::new(resp) })
    }
}
