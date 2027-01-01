//! The optional account. Guests can do everything except the community and Workshop features.
use super::api::ApiRequest;
use super::dto::{Account, ConfirmCode, SettingsPatch};
use super::time::iso_utc;
use super::{Backend, Res};
use crate::error::invalid;
use serde::Deserialize;
use serde_json::json;

/// How long a signed-in session keeps working without reaching the server.
const OFFLINE_GRACE_SECS: i64 = 14 * 24 * 3600;
/// How long a sign-in that was started can be finished. The server gives the browser ten minutes for the sign-in itself, and its own
/// pages come after that: someone who makes a Fluxer account first, with a mail to confirm, needs most of it.
const SIGN_IN_SECS: i64 = 15 * 60;

#[derive(Deserialize)]
struct Session {
    token: String,
    user: SessionUser,
}

#[derive(Deserialize)]
struct SessionUser {
    handle: String,
}

const SUSPENDED_KEY: &str = "account.suspended";

/// Sealed for the signed-in person (hz_vault `set_secret`): by DPAPI on Windows, with a key from the password store on Linux.
pub(crate) const TOKEN_KEY: &str = "account.token";

/// The handle for a dev-gateway session. Debug builds only: a release build always signs in through the browser.
fn dev_handle() -> Option<String> {
    if cfg!(any(debug_assertions, feature = "dev-index-key")) { std::env::var("HORIZON_DEV_HANDLE").ok() } else { None }
}

/// PKCE (S256): the challenge sent when a sign-in starts is base64url(SHA-256(verifier)) without padding, 43 characters. Only this
/// installation knows the verifier, so a sign-in code caught on its way back (another program on the port, a browser extension)
/// cannot be exchanged by anyone else.
fn pkce_challenge(verifier: &str) -> String {
    use sha2::Digest;
    base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, sha2::Sha256::digest(verifier.as_bytes()))
}

/// Where the browser starts a sign-in: the gateway's start page with the state, the local port to come back to and the PKCE challenge.
fn start_url(base: &url::Url, state: &str, port: u16, verifier: &str) -> String {
    format!("{}/auth/fluxer/start?state={state}&port={port}&challenge={}", base.as_str().trim_end_matches('/'), pkce_challenge(verifier))
}

/// Text for the local sign-in page. It can hold the server's error message, which must not be able to add markup to the page.
fn html_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

impl Backend {
    /// The session token. On Windows one an older version stored in plain text is sealed the first time it is read, on Linux at
    /// start (keyring.rs).
    pub(crate) fn token(&self) -> Option<String> {
        // before the vault is locked: it can take a while
        let key = self.key_to_read(TOKEN_KEY);
        self.vault().secret(TOKEN_KEY, key.as_ref()).ok().flatten()
    }

    fn keep_session(&self, s: &Session) -> Res<()> {
        let key = self.key_to_seal();
        self.vault().set_secret(TOKEN_KEY, &s.token, key.as_ref())?;
        self.set_kv("account.handle", &s.user.handle)?;
        self.set_kv(SUSPENDED_KEY, "")?;
        self.set_kv("account.verified", &self.now().to_string())?;
        self.forget_age();
        Ok(())
    }

    /// Forgets the session here, every part even when one fails. The token is overwritten in vault.db and its WAL file too, not
    /// only marked deleted. What the server showed this account (catalog pages, 18+ ones too, and the Workshop list) is cached
    /// under `cache.`, and goes with it.
    fn forget_session(&self) -> Res<()> {
        let mut done: Res<()> = self.vault().set_secret(TOKEN_KEY, "", None).map_err(Into::into);
        for k in ["account.handle", "account.verified", SUSPENDED_KEY] {
            done = done.and(self.set_kv(k, ""));
        }
        done = done.and(self.vault().clear_settings_prefix("cache.").map(|_| ()).map_err(Into::into));
        self.forget_age();
        done
    }

    pub(crate) fn handle(&self) -> Option<String> {
        self.kv("account.handle").filter(|h| !h.is_empty())
    }

    pub fn account_get(&self) -> Account {
        let verified: i64 = self.kv("account.verified").and_then(|s| s.parse().ok()).unwrap_or(0);
        match (self.token(), self.handle()) {
            (Some(_), Some(handle)) if self.now() <= verified + OFFLINE_GRACE_SECS => {
                Account::Member { handle, offline_until: Some(iso_utc(verified + OFFLINE_GRACE_SECS)), suspended: self.kv(SUSPENDED_KEY).as_deref() == Some("1") }
            }
            _ => Account::Guest,
        }
    }

    /// Sign in with Fluxer: opens the browser; the account arrives later through the horizon://auth link (see `account_complete_sign_in`).
    /// In a debug build a dev gateway can still mint a session for the handle in `HORIZON_DEV_HANDLE`.
    pub fn account_sign_in(self: &std::sync::Arc<Self>) -> Res<Account> {
        let Some(handle) = dev_handle() else {
            let (state, verifier) = self.start_sign_in()?;
            // The browser comes back to a one-shot listener on this machine; custom-protocol links are blocked or flaky in several browsers.
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(|_| invalid("Could not prepare a local sign-in."))?;
            let port = listener.local_addr().map_err(|_| invalid("Could not prepare a local sign-in."))?.port();
            let me = std::sync::Arc::clone(self);
            std::thread::spawn(move || me.await_browser(&listener));
            let base = self.gateway_base()?;
            super::browser::open(&start_url(&base, &state, port, &verifier))?;
            return Ok(self.account_get());
        };
        let role = std::env::var("HORIZON_DEV_ROLE").unwrap_or_else(|_| "creator".into());
        let body = json!({ "handle": handle, "role": role });
        let text = self.gateway(ApiRequest::json("POST", String::new(), &body), "dev/session")?;
        let s: Session = serde_json::from_str(&text).map_err(|_| invalid("The server sent an unusable session."))?;
        self.keep_session(&s)?;
        Ok(self.account_get())
    }

    /// The state and verifier of a sign-in. One that can still be finished is used again: someone who presses Sign in twice has two
    /// pages open in the browser, and either of them may be the one they finish.
    pub(crate) fn start_sign_in(&self) -> Res<(String, String)> {
        let random = |bytes: &mut [u8]| -> Res<String> {
            getrandom::fill(bytes).map_err(|_| invalid("Could not prepare a secure sign-in."))?;
            Ok(base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, bytes))
        };
        let (state, started, verifier) = self.pending_sign_in();
        let (state, verifier) = if !state.is_empty() && !verifier.is_empty() && (0..=SIGN_IN_SECS).contains(&(self.now() - started)) {
            (state, verifier)
        } else {
            (random(&mut [0u8; 24])?, random(&mut [0u8; 32])?)
        };
        // "<state> <started> <verifier>": the verifier stays here until the exchange; the browser only ever sees its hash
        self.set_kv("auth.state", &format!("{state} {} {verifier}", self.now()))?;
        Ok((state, verifier))
    }

    /// State, start and verifier of the sign-in that was started last; empty once it is finished.
    fn pending_sign_in(&self) -> (String, i64, String) {
        let saved = self.kv("auth.state").unwrap_or_default();
        let mut parts = saved.split(' ').map(str::to_owned);
        (parts.next().unwrap_or_default(), parts.next().and_then(|s| s.parse().ok()).unwrap_or(0), parts.next().unwrap_or_default())
    }

    /// Waits (for as long as the sign-in can be finished) for the browser to hit /auth on the local listener, then finishes the sign-in.
    pub(crate) fn await_browser(&self, listener: &std::net::TcpListener) {
        use std::io::{BufRead, BufReader, Write};
        let _ = listener.set_nonblocking(true);
        let started = self.now();
        while (0..=SIGN_IN_SECS).contains(&(self.now() - started)) {
            let Ok((mut stream, _)) = listener.accept() else {
                std::thread::sleep(std::time::Duration::from_millis(200));
                continue;
            };
            let _ = stream.set_nonblocking(false);
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
            let mut line = String::new();
            // any program on this PC can connect: a line without an end must not fill the memory
            let _ = BufReader::new(std::io::Read::take(&stream, 8 * 1024)).read_line(&mut line);
            let target = line.split_whitespace().nth(1).unwrap_or("/");
            let url = url::Url::parse(&format!("http://127.0.0.1{target}")).ok();
            let pair = |k: &str| url.as_ref().and_then(|u| u.query_pairs().find(|(n, _)| n == k).map(|(_, v)| v.into_owned()));
            let hit = url.as_ref().is_some_and(|u| u.path() == "/auth");
            let (code, state) = (pair("code"), pair("state"));
            let result = match (hit, code, state) {
                (true, Some(c), Some(s)) => Some(self.account_complete_sign_in(&c, &s)),
                _ => None,
            };
            let (status, title, text) = match &result {
                Some(Ok(_)) => ("200 OK", "You are signed in", "You can close this tab and go back to HorizonMods.".to_owned()),
                Some(Err(e)) => ("400 Bad Request", "Sign-in did not finish", format!("{} Go back to HorizonMods and try again.", crate::error::user_message(e))),
                None => ("404 Not Found", "Nothing here", "This address only completes a HorizonMods sign-in.".to_owned()),
            };
            let text = html_text(&text);
            let page = format!("<!doctype html><meta charset=utf-8><title>HorizonMods</title><body style=\"margin:0;min-height:100vh;display:grid;place-items:center;background:#0b0a1c;color:#e8e4ff;font:16px system-ui\"><main style=\"text-align:center;max-width:420px;padding:32px\"><h1>{title}</h1><p style=\"color:#b9b2e0\">{text}</p></main>");
            let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}", page.len());
            // a stray or forged request must not end the wait: only a finished sign-in does
            if matches!(result, Some(Ok(_))) {
                return;
            }
        }
    }

    /// Finishes a sign-in from the `horizon://auth` link. Only a code started by this installation (matching state, not older than `SIGN_IN_SECS`) is accepted.
    pub fn account_complete_sign_in(&self, code: &str, state: &str) -> Res<Account> {
        let (want, started, verifier) = self.pending_sign_in();
        let age = self.now() - started;
        if want.is_empty() || want != state || !(0..=SIGN_IN_SECS).contains(&age) {
            return Err(invalid("This sign-in link is not for this session. Start again from HorizonMods."));
        }
        let mut body = json!({ "code": code, "state": state });
        // a sign-in started by the version before this one has no verifier; the server then expects none
        if !verifier.is_empty() {
            body["verifier"] = json!(verifier);
        }
        let text = self.gateway(ApiRequest::json("POST", String::new(), &body), "auth/exchange")?;
        let s: Session = serde_json::from_str(&text).map_err(|_| invalid("The server sent an unusable session."))?;
        self.keep_session(&s)?;
        self.set_kv("auth.state", "")?;
        let account = self.account_get();
        self.emit("account", &account);
        Ok(account)
    }

    /// Ends every session of this account on the server (phones, other PCs, the website), then signs out here. If the server cannot be
    /// reached nothing changes, so the person knows the other sessions are still open.
    pub fn account_sign_out_everywhere(&self) -> Res<Account> {
        let (token, _) = self.require_member()?;
        self.gateway(ApiRequest::json("POST", String::new(), &json!({})).with_token(Some(token)), "me/sessions/revoke")?;
        self.sign_out_here()
    }

    /// Deletes the account for good, then signs out here. `handle` is what the person typed to confirm; the server compares it. Installed
    /// mods, loadouts and saves on this PC stay.
    pub fn account_delete(&self, handle: &str) -> Res<Account> {
        let (token, _) = self.require_member()?;
        self.gateway(ApiRequest::json("POST", String::new(), &json!({ "handle": handle.trim() })).with_token(Some(token)), "me/delete")?;
        self.sign_out_here()
    }

    /// Security of the account as the server has it: level, passkeys, recovery codes left and where it is signed in. Passkeys themselves
    /// can only be managed on the website (a passkey belongs to the site's address).
    pub fn account_security(&self) -> Res<serde_json::Value> {
        let (token, _) = self.require_member()?;
        let text = self.gateway(ApiRequest::get(String::new()).with_token(Some(token)), "me/security")?;
        let v: serde_json::Value = serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))?;
        self.note_new_sign_ins(&v);
        Ok(v)
    }

    /// What the team decided about this account and its mods, with what the person asked about each.
    pub fn account_decisions(&self) -> Res<serde_json::Value> {
        let (token, _) = self.require_member()?;
        let text = self.gateway(ApiRequest::get(String::new()).with_token(Some(token)), "me/decisions")?;
        let v: serde_json::Value = serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))?;
        Ok(v["items"].as_array().cloned().unwrap_or_default().into())
    }

    /// Asks the team to look at one of those decisions again. Admins read it; the answer comes as a notification.
    pub fn account_appeal(&self, kind: &str, reference: &str, text: &str) -> Res<()> {
        let (token, _) = self.require_member()?;
        if text.trim().chars().count() < 10 {
            return Err(invalid("Say in a few words why the team should look again (at least 10 characters)."));
        }
        self.gateway(ApiRequest::json("POST", String::new(), &json!({ "kind": kind, "ref": reference, "text": text.trim() })).with_token(Some(token)), "me/appeals")?;
        Ok(())
    }

    /// Tells the person when a sign-in appeared that this app has not seen before (not this one). The first look only records what exists.
    fn note_new_sign_ins(&self, security: &serde_json::Value) {
        let Some(list) = security["sessions"].as_array() else { return };
        let ids: Vec<&str> = list.iter().filter_map(|s| s["id"].as_str()).collect();
        // per account: on a shared PC the other person's sign-ins are not news
        let key = format!("security.sessions.{}", self.handle().unwrap_or_default());
        let known = self.kv(&key);
        if let Some(known) = known {
            let known: Vec<&str> = known.split(',').collect();
            for s in list.iter().filter(|s| s["current"] != true && s["id"].as_str().is_some_and(|id| !known.contains(&id))) {
                let label = s["label"].as_str().unwrap_or("unknown device");
                self.notice("security", &format!("New sign-in to your account: {label}. If it was not you, end it under Security and sign out everywhere."));
            }
        }
        let _ = self.set_kv(&key, &ids.join(","));
    }

    /// Ends one of this account's sign-ins (not this one: that is "Sign out").
    pub fn account_end_session(&self, id: &str) -> Res<()> {
        let (token, _) = self.require_member()?;
        if id.is_empty() || id.len() > 64 || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err(invalid("That sign-in does not exist."));
        }
        self.gateway(ApiRequest::json("DELETE", String::new(), &json!({})).with_token(Some(token)), &format!("me/sessions/{id}"))?;
        Ok(())
    }

    /// A code that lets the website confirm this app's sign-in with a passkey (for risky actions on a Maximum account). The caller opens
    /// the website's confirm page with it; it works once and for five minutes. The short number that comes with it is shown here and on
    /// that page, so the person can check the page is confirming this request.
    pub fn account_confirm_code(&self) -> Res<ConfirmCode> {
        let (token, _) = self.require_member()?;
        let text = self.gateway(ApiRequest::json("POST", String::new(), &json!({})).with_token(Some(token)), "me/stepup/begin")?;
        let v: serde_json::Value = serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))?;
        let code = v["code"].as_str().filter(|c| !c.is_empty() && c.len() < 2048).map(str::to_owned).ok_or_else(|| invalid("The server sent something unexpected."))?;
        // a few digits; anything else is left out rather than shown, and an older server sends none
        let match_number = v["match"].as_str().map(str::trim).filter(|m| !m.is_empty() && m.len() <= 16 && m.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ' || c == '-')).map(str::to_owned);
        Ok(ConfirmCode { code, match_number })
    }

    /// Signs out here at once and ends this sign-in on the server, so a copy of the token stops working. The server is told in the
    /// background: without a connection the person is signed out all the same.
    pub fn account_sign_out(&self) -> Res<Account> {
        if let (Some(token), Ok(base)) = (self.token(), self.gateway_base()) {
            let req = ApiRequest::json("POST", format!("{}/me/sign-out", base.as_str().trim_end_matches('/')), &json!({})).with_token(Some(token));
            let api = self.deps.api.clone();
            std::thread::spawn(move || api.call(req));
        }
        self.sign_out_here()
    }

    fn sign_out_here(&self) -> Res<Account> {
        self.forget_session()?;
        // The adult-content choice belongs to the account: the next person on this PC starts with it off.
        self.settings_update(SettingsPatch { nsfw: Some(false), ..Default::default() })?;
        Ok(Account::Guest)
    }

    fn birth_key(&self) -> String {
        format!("account.birth.{}", self.handle().unwrap_or_default())
    }

    fn note_birth(&self, me: &str) {
        let set = serde_json::from_str::<serde_json::Value>(me).is_ok_and(|v| v["birthSet"] == true);
        let _ = self.set_kv(&self.birth_key(), if set { "1" } else { "" });
    }

    /// Whether the server said lately that the signed-in account has given a date of birth.
    pub(crate) fn birth_is_set(&self) -> bool {
        self.kv(&self.birth_key()).as_deref() == Some("1")
    }

    /// Whether the signed-in account has given a date of birth and is 18 or older, as the server sees it. Guests are not asked.
    pub fn account_age(&self) -> Res<serde_json::Value> {
        let Ok((token, _)) = self.require_member() else { return Ok(json!({ "adult": false, "birthSet": true })) };
        let text = self.gateway(ApiRequest::get(String::new()).with_token(Some(token)), "me")?;
        self.note_birth(&text);
        let me: serde_json::Value = serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))?;
        let (adult, birth_set) = (me["adult"].as_bool().unwrap_or(false), me["birthSet"].as_bool().unwrap_or(false));
        self.note_age(birth_set, adult);
        Ok(json!({ "adult": adult, "birthSet": birth_set }))
    }

    /// Given once, right after signing in: only the year and month leave this computer's form, the server keeps nothing more.
    pub fn account_set_birth(&self, year: i32, month: u32) -> Res<serde_json::Value> {
        let (token, _) = self.require_member()?;
        if !(1900..=3000).contains(&year) || !(1..=12).contains(&month) {
            return Err(invalid("Choose the month and the year you were born."));
        }
        self.gateway(ApiRequest::json("PUT", String::new(), &json!({ "year": year, "month": month })).with_token(Some(token)), "me/birth")?;
        self.account_age()
    }

    /// The server took this session just now, so the time it may be used without the server starts again.
    pub(crate) fn note_session_works(&self) {
        let verified: i64 = self.kv("account.verified").and_then(|s| s.parse().ok()).unwrap_or(0);
        // Not after signing out while the answer was on its way, and at most one write an hour.
        if self.token().is_none() || self.now() - verified < 3600 {
            return;
        }
        let was_out = matches!(self.account_get(), Account::Guest);
        let _ = self.set_kv("account.verified", &self.now().to_string());
        if was_out {
            self.emit("account", &self.account_get());
        }
    }

    /// The server no longer accepts this session: forget it and tell the UI.
    pub(crate) fn expire_session(&self) {
        let was_in = self.token().is_some();
        let _ = self.forget_session();
        if was_in {
            self.notice("account", "You've been logged out. Sign in again to use your account.");
        }
        self.emit("account", &Account::Guest);
    }

    /// The server said this account is suspended ("1"), or nothing. Set and cleared by what the server answers.
    pub(crate) fn note_suspended(&self, suspended: bool) {
        let was = self.kv(SUSPENDED_KEY).as_deref() == Some("1");
        if was == suspended || self.token().is_none() {
            return;
        }
        let _ = self.set_kv(SUSPENDED_KEY, if suspended { "1" } else { "" });
        if suspended {
            self.notice("account", "This account is suspended. You can still play and use your installed mods, but the server refuses uploads, ratings, comments and follows. Think this is a mistake? Sign out and sign in again: the page in your browser has a form to ask for another look.");
        }
        self.emit("account", &self.account_get());
    }

    /// For what a suspended account can't do, even when nothing reaches the server yet (a new Workshop project).
    pub(crate) fn require_active_member(&self) -> Res<(String, String)> {
        let who = self.require_member()?;
        if self.kv(SUSPENDED_KEY).as_deref() == Some("1") {
            return Err(invalid("This account is suspended, so it can't start or upload projects. Think this is a mistake? Sign out and sign in again: the page in your browser has a form to ask for another look."));
        }
        Ok(who)
    }

    pub(crate) fn require_member(&self) -> Res<(String, String)> {
        match (self.token(), self.handle(), self.account_get()) {
            (Some(t), Some(h), Account::Member { .. }) => Ok((t, h)),
            // Too long without the server: say so, instead of refusing everything while the app looks signed in.
            (Some(_), Some(_), Account::Guest) => {
                self.expire_session();
                Err(invalid("You've been logged out. Sign in again to use your account."))
            }
            _ => Err(invalid("Sign in to use the Workshop.")),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_pkce_challenge_is_the_s256_one() {
        // the example in RFC 7636, appendix B
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(super::pkce_challenge(verifier), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        let base = url::Url::parse("https://gw.example/v1/").unwrap();
        assert_eq!(super::start_url(&base, "st", 4321, verifier), "https://gw.example/v1/auth/fluxer/start?state=st&port=4321&challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn the_sign_in_page_shows_server_text_as_text() {
        assert_eq!(super::html_text(r#"<img src=x onerror="go()"> & 'more'"#), "&lt;img src=x onerror=&quot;go()&quot;&gt; &amp; &#39;more&#39;");
        assert_eq!(super::html_text("Try again."), "Try again.");
    }
}
