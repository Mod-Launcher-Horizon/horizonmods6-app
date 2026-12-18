//! The gateway REST client behind a trait, so every command is testable without a network.
use crate::error::{invalid, not_found, offline};
use hz_kernel::{AppError, ErrorCode};
use serde_json::Value;
use std::time::Duration;

pub struct ApiRequest {
    pub method: &'static str,
    pub url: String,
    pub token: Option<String>,
    pub body: Option<(&'static str, Vec<u8>)>,
}

impl ApiRequest {
    pub fn get(url: String) -> Self {
        Self { method: "GET", url, token: None, body: None }
    }
    pub fn with_token(mut self, token: Option<String>) -> Self {
        self.token = token;
        self
    }
    pub fn json(method: &'static str, url: String, body: &Value) -> Self {
        Self { method, url, token: None, body: Some(("application/json", body.to_string().into_bytes())) }
    }
    pub fn raw(method: &'static str, body: Vec<u8>) -> Self {
        Self { method, url: String::new(), token: None, body: Some(("application/octet-stream", body)) }
    }
    pub fn bytes(url: String, body: Vec<u8>) -> Self {
        Self { method: "POST", url, token: None, body: Some(("application/octet-stream", body)) }
    }
}

pub trait Api: Send + Sync {
    /// Returns the response body of a 2xx answer; anything else is an `AppError`
    /// (network trouble carries `kind=network`, see `error::offline`).
    fn call(&self, req: ApiRequest) -> Result<String, AppError>;
}

pub struct ReqwestApi {
    client: reqwest::blocking::Client,
}

impl ReqwestApi {
    pub fn new() -> Result<Self, AppError> {
        let client = reqwest::blocking::Client::builder()
            .user_agent("HorizonMods")
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| AppError::new(ErrorCode::Internal, e.to_string()))?;
        Ok(Self { client })
    }
}

fn error_code(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    v.pointer("/error/code")?.as_str().map(str::to_owned)
}

/// The gateway writes its messages in lower case without a full stop; shown alone in a toast they read as sentences.
fn sentence(m: &str) -> String {
    let mut c = m.trim().chars();
    let Some(first) = c.next() else { return String::new() };
    let mut s: String = first.to_uppercase().chain(c).collect();
    if !s.ends_with(['.', '!', '?']) {
        s.push('.');
    }
    s
}

/// The gateway always answers errors as `{"error":{"code","message"}}`.
fn server_message(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    v.pointer("/error/message")?.as_str().map(str::to_owned)
}

impl Api for ReqwestApi {
    fn call(&self, req: ApiRequest) -> Result<String, AppError> {
        let method = reqwest::Method::from_bytes(req.method.as_bytes()).map_err(|e| invalid(e.to_string()))?;
        let mut r = self.client.request(method, &req.url);
        if let Some(t) = &req.token {
            r = r.bearer_auth(t);
        }
        if let Some((ctype, body)) = req.body {
            r = r.header(reqwest::header::CONTENT_TYPE, ctype).body(body);
        }
        let resp = r.send().map_err(|e| offline(format!("Can't reach the HorizonMods server ({e}).")))?;
        let status = resp.status();
        let text = resp.text().map_err(|e| offline(format!("The server connection dropped ({e}).")))?;
        if status.is_success() {
            return Ok(text);
        }
        let msg = server_message(&text).map(|m| sentence(&m)).unwrap_or_else(|| format!("The server answered {status}."));
        match error_code(&text).as_deref() {
            Some("adult_only") => return Err(invalid("This mod is for people aged 18 and over. Sign in and give your date of birth to open it.")),
            Some("suspended") => return Err(invalid("This account is suspended, so the server refuses its requests. Ask the HorizonMods team if you think this is a mistake.")),
            // The server answered and said no: that is not being offline, so the app must not switch to its offline mode.
            Some("storage_off") => return Err(invalid("Publishing is not open yet: the server has no place to keep packs. Your pack is built and nothing was lost.")),
            Some("repo_unreachable") => return Err(invalid(msg)),
            _ => {}
        }
        Err(match status.as_u16() {
            404 => not_found(msg),
            401 | 403 => AppError::new(ErrorCode::Invalid, format!("{msg} Sign in and try again.")),
            500..=599 => offline(msg),
            _ => invalid(msg),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_gateway_error_message() {
        assert_eq!(server_message(r#"{"error":{"code":"x","message":"no such project"}}"#).as_deref(), Some("no such project"));
        assert_eq!(server_message("<html>"), None);
        assert_eq!(error_code(r#"{"error":{"code":"suspended","message":"x"}}"#).as_deref(), Some("suspended"));
        assert_eq!(error_code("nope"), None);
        assert_eq!(error_code(r#"{"error":{"code":"storage_off","message":"x"}}"#).as_deref(), Some("storage_off"));
    }

    #[test]
    fn server_messages_read_as_sentences() {
        assert_eq!(sentence("uploaded packs cannot be checked automatically"), "Uploaded packs cannot be checked automatically.");
        assert_eq!(sentence("Already fine."), "Already fine.");
        assert_eq!(sentence("  "), "");
    }
}
