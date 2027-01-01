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

/// What the player reads when the server can't be reached at all, or the answer broke off half way.
pub(crate) const UNREACHABLE: &str = "Can't reach the HorizonMods server. Check your internet connection and try again.";
const DROPPED: &str = "The connection to the HorizonMods server dropped. Try again.";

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
        // reqwest's own text holds the whole request address and its error chain: not for the player
        let resp = r.send().map_err(|e| match hz_wire::not_secure(&e) {
            Some(why) => offline(why).with(NOT_SECURE, 1),
            None => offline(UNREACHABLE),
        })?;
        let status = resp.status();
        let wait = resp.headers().get(reqwest::header::RETRY_AFTER).and_then(|v| v.to_str().ok()).map(str::to_owned);
        let text = resp.text().map_err(|_| offline(DROPPED))?;
        if status.is_success() {
            return Ok(text);
        }
        let e = server_error(status, &text);
        Err(if let (429, Some(wait)) = (status.as_u16(), wait) { e.with(RETRY_AFTER, wait) } else { e })
    }
}

/// In the context of an error: the server was there, but the connection was not private. The message says what to do about it.
pub(crate) const NOT_SECURE: &str = "notSecure";

/// In the context of an error: the seconds after which the server takes requests again.
pub(crate) const RETRY_AFTER: &str = "retryAfter";

/// All there is to say to someone who is signed in and gave their date of birth.
pub(crate) const ADULT_ONLY: &str = "This mod is for people aged 18 and over.";

/// What the app shows, and whether it counts as offline, when the gateway answers an error.
fn server_error(status: reqwest::StatusCode, text: &str) -> AppError {
    let msg = server_message(text).map(|m| sentence(&m)).unwrap_or_else(|| format!("The server answered {status}."));
    match error_code(text).as_deref() {
        Some("adult_only") => return invalid(format!("{ADULT_ONLY} Sign in and turn on \"Show adult content in Discover\" in Settings: it asks for your date of birth once.")),
        Some("suspended") => return invalid("This account is suspended, so the server refuses its requests. Think this is a mistake? Sign out and sign in again: the page in your browser has a form to ask for another look."),
        // Signing in again changes nothing about a lock; the message holds the moderator's reason.
        Some("profile_locked") => return invalid(msg),
        // The server answered and said no: that is not being offline, so the app must not switch to its offline mode.
        Some("storage_off") => return invalid("Publishing is not open yet: the server has no place to keep packs. Your pack is built and nothing was lost."),
        Some("repo_unreachable") => return invalid(msg),
        // a page text over the server's limit in bytes: letters outside English take two to four each
        Some("too_large") if msg.split(' ').find_map(|w| w.parse::<u64>().ok()).is_some_and(|limit| limit < 1_000_000) => return invalid("That text is too long for the server. Shorten it and save again."),
        // No signed index yet (the index repository is not set up): the launcher works as before without one. The
        // index is fetched at every start, so treating this as offline put the whole app in offline mode.
        Some("index_off") => return invalid(msg),
        // A forge whose sign-in the server has not set up yet: also a plain no, not a server that is down.
        Some(code @ ("github_off" | "gitlab_off" | "codeberg_off")) => {
            let forge = match code {
                "gitlab_off" => "GitLab",
                "codeberg_off" => "Codeberg",
                _ => "GitHub",
            };
            return invalid(format!("Verifying with {forge} is not open on the server yet. Use another way to prove the repository for now."));
        }
        _ => {}
    }
    match status.as_u16() {
        404 => not_found(msg),
        // "this session was ended, sign in again" needs no second "sign in"
        401 | 403 if msg.to_lowercase().contains("sign in") || msg.to_lowercase().contains("sign-in") => invalid(msg),
        401 | 403 => AppError::new(ErrorCode::Invalid, format!("{msg} Sign in and try again.")),
        500..=599 => offline(msg),
        _ => invalid(msg),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_text_the_server_finds_too_long_is_said_in_words() {
        let s = |n: u16| reqwest::StatusCode::from_u16(n).unwrap();
        let too_long = |limit: u64| crate::error::user_message(&server_error(s(413), &format!(r#"{{"error":{{"code":"too_large","message":"body exceeds {limit} bytes"}}}}"#)));
        assert_eq!(too_long(16384), "That text is too long for the server. Shorten it and save again.");
        assert_eq!(too_long(134_217_728), "Body exceeds 134217728 bytes.", "a pack, not a text");
    }

    #[test]
    fn an_unreachable_server_is_said_without_the_request_address() {
        // nothing listens on port 9 of this machine: the connection is refused at once
        let e = ReqwestApi::new().unwrap().call(ApiRequest::get("http://127.0.0.1:9/v1/mods?sort=trending&page=1".into())).unwrap_err();
        assert!(crate::error::is_offline(&e));
        assert_eq!(crate::error::user_message(&e), UNREACHABLE);
    }

    #[test]
    fn a_wrong_date_or_a_program_that_opens_connections_is_not_a_missing_internet_connection() {
        for (answer, word) in [("past", "date and time"), ("future", "date and time"), ("stranger", "security program")] {
            let e = ReqwestApi::new().unwrap().call(ApiRequest::get(format!("https://127.0.0.1:{}/v1/mods", tls_server(answer)))).unwrap_err();
            let said = crate::error::user_message(&e);
            assert!(crate::error::is_offline(&e) && e.context.contains_key(NOT_SECURE) && said.contains(word) && !said.contains("internet connection"), "{answer}: {said}");
        }
    }

    /// Answers the start of a secure connection with a recorded certificate (crates/hz-wire/tests/tls), and nothing after it.
    fn tls_server(answer: &str) -> u16 {
        use std::io::{Read, Write};
        let bytes = std::fs::read(format!("{}/../crates/hz-wire/tests/tls/{answer}.bin", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut c in server.incoming().flatten() {
                let _ = c.read(&mut [0; 4096]).and_then(|_| c.write_all(&bytes)).and_then(|()| c.read(&mut [0; 64]));
            }
        });
        port
    }

    #[test]
    fn extracts_gateway_error_message() {
        assert_eq!(server_message(r#"{"error":{"code":"x","message":"no such project"}}"#).as_deref(), Some("no such project"));
        assert_eq!(server_message("<html>"), None);
        assert_eq!(error_code(r#"{"error":{"code":"suspended","message":"x"}}"#).as_deref(), Some("suspended"));
        assert_eq!(error_code("nope"), None);
        assert_eq!(error_code(r#"{"error":{"code":"storage_off","message":"x"}}"#).as_deref(), Some("storage_off"));
        assert_eq!(error_code(r#"{"error":{"code":"gitlab_off","message":"x"}}"#).as_deref(), Some("gitlab_off"));
    }

    #[test]
    fn no_signed_index_yet_is_a_plain_no_not_being_offline() {
        let s = |n: u16| reqwest::StatusCode::from_u16(n).unwrap();
        let answered = server_error(s(503), r#"{"error":{"code":"index_off","message":"no signed index is published yet"}}"#);
        assert!(!crate::error::is_offline(&answered));
        assert_eq!(crate::error::user_message(&answered), "No signed index is published yet.");
        let ended = server_error(s(401), r#"{"error":{"code":"unauthorized","message":"this session was ended, sign in again"}}"#);
        assert_eq!(crate::error::user_message(&ended), "This session was ended, sign in again.");
        assert!(crate::error::is_offline(&server_error(s(502), "<html>Bad gateway</html>")));
    }

    #[test]
    fn a_forge_that_is_not_set_up_is_a_plain_no_not_being_offline() {
        let unavailable = reqwest::StatusCode::SERVICE_UNAVAILABLE;
        for (code, forge) in [("github_off", "GitHub"), ("gitlab_off", "GitLab"), ("codeberg_off", "Codeberg")] {
            let e = server_error(unavailable, &format!(r#"{{"error":{{"code":"{code}","message":"x"}}}}"#));
            assert_eq!(e.code, ErrorCode::Invalid, "{code}");
            assert!(e.message.contains(forge), "{code}: {}", e.message);
        }
        let down = server_error(unavailable, r#"{"error":{"code":"internal","message":"broken"}}"#);
        assert_eq!(down.code, ErrorCode::Io, "any other 5xx still means the server is unreachable");
    }

    #[test]
    fn a_locked_profile_shows_the_reason_and_does_not_ask_to_sign_in_again() {
        let e = server_error(reqwest::StatusCode::FORBIDDEN, r#"{"error":{"code":"profile_locked","message":"a moderator locked your picture, banner and bio: advertising"}}"#);
        assert_eq!((e.code, e.message.as_str()), (ErrorCode::Invalid, "A moderator locked your picture, banner and bio: advertising."));
    }

    /// The server's own answers, through the same wording the app shows: once a capital letter was enough to miss them.
    #[test]
    fn every_answer_that_ends_a_session_is_recognised_as_one() {
        let said = |code: &str, m: &str| {
            let e = server_error(reqwest::StatusCode::UNAUTHORIZED, &json!({"error": {"code": code, "message": m}}).to_string());
            super::super::catalog::session_gone(&crate::error::user_message(&e))
        };
        for m in ["invalid or expired token", "unknown user", "this session was ended, sign in again", "this account needs a new sign-in with a passkey", "this account now uses Maximum security, sign in again"] {
            assert!(said("bad_token", m), "{m}");
        }
        assert!(!said("passkey_failed", "the passkey check did not pass"));
    }

    #[test]
    fn server_messages_read_as_sentences() {
        assert_eq!(sentence("uploaded packs cannot be checked automatically"), "Uploaded packs cannot be checked automatically.");
        assert_eq!(sentence("Already fine."), "Already fine.");
        assert_eq!(sentence("  "), "");
    }
}
