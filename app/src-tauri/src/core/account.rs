//! The optional account. Guests can do everything except the community and Workshop features.
use super::api::ApiRequest;
use super::dto::Account;
use super::time::iso_utc;
use super::{Backend, Res};
use crate::error::invalid;
use serde::Deserialize;
use serde_json::json;

/// How long a signed-in session keeps working without reaching the server.
const OFFLINE_GRACE_SECS: i64 = 14 * 24 * 3600;

#[derive(Deserialize)]
struct Session {
    token: String,
    user: SessionUser,
}

#[derive(Deserialize)]
struct SessionUser {
    handle: String,
}

impl Backend {
    pub(crate) fn token(&self) -> Option<String> {
        self.kv("account.token").filter(|t| !t.is_empty())
    }

    pub(crate) fn handle(&self) -> Option<String> {
        self.kv("account.handle").filter(|h| !h.is_empty())
    }

    pub fn account_get(&self) -> Account {
        let verified: i64 = self.kv("account.verified").and_then(|s| s.parse().ok()).unwrap_or(0);
        match (self.token(), self.handle()) {
            (Some(_), Some(handle)) if self.now() <= verified + OFFLINE_GRACE_SECS => Account::Member { handle, offline_until: Some(iso_utc(verified + OFFLINE_GRACE_SECS)) },
            _ => Account::Guest,
        }
    }

    /// Sign in with Fluxer: opens the browser; the account arrives later through the horizon://auth link (see `account_complete_sign_in`).
    /// A dev gateway can still mint a session for the handle in `HORIZON_DEV_HANDLE`.
    pub fn account_sign_in(&self) -> Res<Account> {
        if std::env::var("HORIZON_DEV_HANDLE").is_err() {
            let mut raw = [0u8; 24];
            getrandom::fill(&mut raw).map_err(|_| invalid("Could not prepare a secure sign-in."))?;
            let state = base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, raw);
            self.set_kv("auth.state", &format!("{state} {}", self.now()))?;
            let base = self.gateway_base()?;
            super::browser::open(&format!("{}/auth/fluxer/start?state={state}", base.as_str().trim_end_matches('/')))?;
            return Ok(self.account_get());
        }
        let handle = std::env::var("HORIZON_DEV_HANDLE").map_err(|_| invalid("Sign-in is not available yet: no account provider is connected to this build. You can keep using HorizonMods as a guest."))?;
        let role = std::env::var("HORIZON_DEV_ROLE").unwrap_or_else(|_| "creator".into());
        let body = json!({ "handle": handle, "role": role });
        let text = self.gateway(ApiRequest::json("POST", String::new(), &body), "dev/session")?;
        let s: Session = serde_json::from_str(&text).map_err(|_| invalid("The server sent an unusable session."))?;
        self.set_kv("account.token", &s.token)?;
        self.set_kv("account.handle", &s.user.handle)?;
        self.set_kv("account.verified", &self.now().to_string())?;
        Ok(self.account_get())
    }

    /// Finishes a sign-in from the `horizon://auth` link. Only a code started by this installation (matching state, under 15 minutes old) is accepted.
    pub fn account_complete_sign_in(&self, code: &str, state: &str) -> Res<Account> {
        let pending = self.kv("auth.state").unwrap_or_default();
        let (want, started) = pending.split_once(' ').unwrap_or(("", "0"));
        let age = self.now() - started.parse::<i64>().unwrap_or(0);
        if want.is_empty() || want != state || !(0..=900).contains(&age) {
            return Err(invalid("This sign-in link is not for this session. Start again from HorizonMods."));
        }
        let text = self.gateway(ApiRequest::json("POST", String::new(), &json!({ "code": code, "state": state })), "auth/exchange")?;
        let s: Session = serde_json::from_str(&text).map_err(|_| invalid("The server sent an unusable session."))?;
        self.set_kv("account.token", &s.token)?;
        self.set_kv("account.handle", &s.user.handle)?;
        self.set_kv("account.verified", &self.now().to_string())?;
        self.set_kv("auth.state", "")?;
        let account = self.account_get();
        self.emit("account", &account);
        Ok(account)
    }

    pub fn account_sign_out(&self) -> Res<Account> {
        for k in ["account.token", "account.handle", "account.verified"] {
            self.set_kv(k, "")?;
        }
        Ok(Account::Guest)
    }

    pub(crate) fn require_member(&self) -> Res<(String, String)> {
        match (self.token(), self.handle(), self.account_get()) {
            (Some(t), Some(h), Account::Member { .. }) => Ok((t, h)),
            _ => Err(invalid("Sign in to use the Workshop.")),
        }
    }
}
