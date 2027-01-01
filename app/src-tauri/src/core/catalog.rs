//! Gateway access (catalog, tickets) with an offline cache for what the UI shows on its landing screens.
use super::api::ApiRequest;
use super::{Backend, Res};
use crate::error::{invalid, is_offline, not_found, offline};
use super::dto::Transfer;
use super::require_ident;
use hz_kernel::{AppError, ErrorCode};
use serde::Deserialize;
use serde_json::Value;
use std::sync::atomic::Ordering;
use url::Url;

/// Production API. A debug build can point elsewhere with HORIZON_GATEWAY_URL=http://localhost:8787/v1.
const DEFAULT_GATEWAY: &str = "https://horizon-gateway.horizon-gateway.workers.dev/v1";
const CLASSES: [&str; 4] = ["plugin", "asset", "hook", "bundle"];
const SORTS: [&str; 4] = ["trending", "new", "updated", "rating"];
const MAX_PACK_BYTES: u64 = 4 << 30;
/// The server can't be reached, and the page was not loaded before.
const NOT_KEPT: &str = "Can't reach the HorizonMods server, and this was not loaded earlier, so there is nothing to show yet.";
/// The server can't be reached, and something was typed into the search: only what was browsed earlier is kept.
const SEARCH_OFFLINE: &str = "Searching needs the HorizonMods server, which can't be reached right now. Clear the search to see what Discover loaded earlier.";

const SUSPENDED: &str = "This account is suspended"; // how the message for the server's "suspended" begins (api.rs)

/// The server's wording when it no longer accepts the saved session: it ran out, it was ended from another device, the account moved to
/// Maximum and needs a new sign-in with a passkey, or the account is gone (the database was cleared).
pub(crate) fn session_gone(msg: &str) -> bool {
    let msg = msg.to_lowercase(); // shown messages start with a capital
    ["invalid or expired token", "this session was ended", "needs a new sign-in with a passkey", "now uses maximum security", "unknown user"].iter().any(|m| msg.contains(m))
}

/// Plain http is only accepted for a gateway on this machine, so tokens and downloads never travel in the clear.
fn validate_gateway(raw: &str) -> Res<Url> {
    let url = Url::parse(raw).map_err(|_| invalid("The server address in settings is not a valid URL."))?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    let scheme_ok = url.scheme() == "https" || (url.scheme() == "http" && local);
    if !scheme_ok || !url.username().is_empty() || url.password().is_some() || url.query().is_some() {
        return Err(invalid("The server address must be https (or http on this computer) without credentials."));
    }
    Ok(url)
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct SearchIn {
    q: Option<String>,
    class: Option<String>,
    topic: Option<String>,
    build: Option<String>,
    sort: Option<String>,
    page: Option<u32>,
}

fn is_build(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    (2..=4).contains(&parts.len()) && parts.iter().all(|p| !p.is_empty() && p.len() <= 6 && p.bytes().all(|b| b.is_ascii_digit()))
}

fn is_topic(s: &str) -> bool {
    (2..=24).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn search_params(q: &SearchIn, nsfw: bool) -> Res<String> {
    let mut s = url::form_urlencoded::Serializer::new(String::new());
    if let Some(v) = &q.q {
        if v.chars().count() > 80 {
            return Err(invalid("Search text is too long (80 characters at most)."));
        }
        s.append_pair("q", v);
    }
    if let Some(v) = &q.class {
        if !CLASSES.contains(&v.as_str()) {
            return Err(invalid("Unknown mod type."));
        }
        s.append_pair("class", v);
    }
    if let Some(v) = &q.topic {
        if !is_topic(v) {
            return Err(invalid("Unknown topic."));
        }
        s.append_pair("topic", v);
    }
    if let Some(v) = &q.build {
        if !is_build(v) {
            return Err(invalid("That is not a game build number."));
        }
        s.append_pair("build", v);
    }
    if let Some(v) = &q.sort {
        if !SORTS.contains(&v.as_str()) {
            return Err(invalid("Unknown sort order."));
        }
        s.append_pair("sort", v);
    }
    if let Some(p) = q.page {
        if !(1..=1000).contains(&p) {
            return Err(invalid("Page out of range."));
        }
        s.append_pair("page", &p.to_string());
    }
    if nsfw {
        s.append_pair("nsfw", "1");
    }
    Ok(s.finish())
}

#[derive(Deserialize)]
struct Ticket {
    url: String,
    sha256: String,
    size: u64,
}

impl Backend {
    pub(crate) fn gateway_base(&self) -> Res<Url> {
        // debug builds only: in a release build nothing in the environment or the library file can send sign-ins and downloads to another server
        let other = if cfg!(any(debug_assertions, feature = "dev-index-key")) { std::env::var("HORIZON_GATEWAY_URL").ok().or_else(|| self.kv("gateway.url")) } else { None };
        validate_gateway(other.as_deref().unwrap_or(DEFAULT_GATEWAY))
    }

    fn set_online(&self, on: bool) {
        if self.online.swap(on, Ordering::Relaxed) != on {
            self.emit("online", &on);
        }
    }

    /// One gateway round trip; `path` is relative to the base URL (with its query string).
    pub(crate) fn gateway(&self, mut req: ApiRequest, path: &str) -> Res<String> {
        let base = self.gateway_base()?;
        req.url = format!("{}/{}", base.as_str().trim_end_matches('/'), path);
        let had_token = req.token.is_some();
        let result = self.deps.api.call(req);
        match &result {
            Ok(_) => {
                self.set_online(true);
                if had_token {
                    self.note_session_works();
                    self.note_suspended(false);
                }
            }
            Err(e) if had_token && e.message.starts_with(SUSPENDED) => self.note_suspended(true),
            Err(e) if is_offline(e) => self.set_online(false),
            // The server only keeps a session for a while. When it says so, the account is signed out here too, so the app asks to sign in again instead of failing every call.
            Err(e) if had_token && session_gone(&crate::error::user_message(e)) => self.expire_session(),
            Err(_) => {}
        }
        result.map_err(|e| if had_token && e.message.starts_with(super::api::ADULT_ONLY) && self.birth_is_set() { invalid(super::api::ADULT_ONLY) } else { e })
    }

    /// The signed-in account rides along, so adult mods can be shown to adults. A session that has run out or a suspended
    /// account must not break what is public, such as the list of withdrawn mods: that is retried as a guest.
    pub(crate) fn gateway_get_text(&self, path: &str) -> Res<String> {
        let Some(token) = self.token() else { return self.gateway(ApiRequest::get(String::new()), path) };
        match self.gateway(ApiRequest::get(String::new()).with_token(Some(token)), path) {
            Err(e) if session_gone(&crate::error::user_message(&e)) || e.message.starts_with(SUSPENDED) => self.gateway(ApiRequest::get(String::new()), path),
            other => other,
        }
    }

    pub(crate) fn gateway_get_json(&self, path: &str) -> Res<Value> {
        let text = self.gateway_get_text(path)?;
        serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))
    }

    /// Screenshot sources of a mod, ready for an <img>. General mods give their public address (the WebView caches it);
    /// adult ones need the sign-in, so the bytes are fetched here and handed over as a data address, never written to disk.
    /// `limit` keeps a tile that only needs the first picture from fetching them all.
    pub fn catalog_gallery(&self, ident: &str, limit: Option<usize>) -> Res<Vec<String>> {
        require_ident(ident)?;
        let list = self.gateway_get_json(&format!("mods/{ident}/gallery"))?;
        let adult = list["adult"].as_bool().unwrap_or(false);
        let items = list["items"].as_array().cloned().unwrap_or_default();
        items
            .iter()
            .enumerate()
            .take(limit.unwrap_or(usize::MAX))
            .map(|(n, it)| {
                // a before/after pair is marked on the address, which changes nothing about what is loaded
                let mark = match (it["pair"]["side"].as_str(), it["pair"]["n"].as_u64()) {
                    (Some(side @ ("before" | "after")), Some(pair)) => format!("#{side}={pair}"),
                    _ => String::new(),
                };
                let source = if adult {
                    super::data_url(&self.gateway_get_json(&format!("mods/{ident}/images/{n}/data"))?)?
                } else {
                    it["url"].as_str().map(str::to_owned).ok_or_else(|| invalid("The server sent something unexpected."))?
                };
                Ok(source + &mark)
            })
            .collect()
    }

    /// Network answer, or the last good one when the network is down. `adult`: 18+ mods were asked for, and the key says so; an
    /// 18+ page fetched without that is not kept. Every `cache.` entry goes when the account signs out or its session ends.
    fn cached_get(&self, path: &str, cache_key: &str, adult: bool) -> Res<Value> {
        match self.gateway_get_json(path) {
            Ok(v) => {
                if adult || v["nsfw"] != true {
                    self.set_kv(cache_key, &v.to_string())?;
                }
                Ok(v)
            }
            Err(e) if is_offline(&e) => self.kv(cache_key).and_then(|s| serde_json::from_str(&s).ok()).ok_or_else(|| offline(NOT_KEPT)),
            Err(e) => Err(e),
        }
    }

    pub fn catalog_discover(&self) -> Res<Value> {
        let build = self.active_install().ok().and_then(|i| i.dto.build).filter(|b| is_build(b));
        let nsfw = self.stored_settings().nsfw;
        let mut q = url::form_urlencoded::Serializer::new(String::new());
        if let Some(b) = build {
            q.append_pair("build", &b);
        }
        if nsfw {
            q.append_pair("nsfw", "1");
        }
        self.cached_get(&format!("discover?{}", q.finish()), if nsfw { "cache.discover.18" } else { "cache.discover" }, nsfw)
    }

    /// One page of mods. Pages browsed without search text are kept for when the server can't be reached, under what was
    /// asked (so a page with 18+ mods is only shown again to a request for them); typed searches are not kept, as there is
    /// no end to them, and say so when offline.
    pub fn catalog_search(&self, query: Value) -> Res<Value> {
        let q: SearchIn = serde_json::from_value(query).map_err(|_| invalid("The search is not valid."))?;
        let nsfw = self.stored_settings().nsfw;
        let params = search_params(&q, nsfw)?;
        if q.q.as_deref().is_none_or(|t| t.trim().is_empty()) {
            return self.cached_get(&format!("mods?{params}"), &format!("cache.search.{params}"), nsfw);
        }
        self.gateway_get_json(&format!("mods?{params}")).map_err(|e| if is_offline(&e) { offline(SEARCH_OFFLINE) } else { e })
    }

    pub fn catalog_detail(&self, ident: &str) -> Res<Value> {
        require_ident(ident)?;
        let nsfw = self.stored_settings().nsfw;
        // an ident has no ".", so "18." can't be read as part of one
        self.cached_get(&format!("mods/{ident}"), &format!("cache.detail.{}{ident}", if nsfw { "18." } else { "" }), nsfw)
    }

    /// The newest offered version of a needed mod that lies in all of `ranges`, and if there is one also in what the switched-on
    /// mods accept: the launch is refused with any other. A test version only when no release fits. `None`: no version does.
    pub fn catalog_fitting(&self, ident: &str, ranges: &[String]) -> Res<Option<String>> {
        require_ident(ident)?;
        self.index_latest(ident)?; // a mod the copy here does not know yet is looked for once
        let offered: Vec<(bool, semver::Version)> = match self.index_for_install()? {
            Some(index) => {
                let releases = index.find_mod(ident).filter(|m| m.revoked.is_none()).map(|m| m.releases.as_slice()).unwrap_or_default();
                releases.iter().filter(|r| r.revoked.is_none() && !r.withdrawn).filter_map(|r| Some((r.channel == "release", r.rev.parse().ok()?))).collect()
            }
            None => {
                let detail = self.gateway_get_json(&format!("mods/{ident}"))?;
                let all = detail["versions"].as_array().cloned().unwrap_or_default();
                all.iter().filter(|v| v["status"] == "published").filter_map(|v| Some((v["channel"] == "release", v["rev"].as_str()?.parse().ok()?))).collect()
            }
        };
        let on: Vec<String> = self.needed_by(ident)?.into_iter().map(|(_, range)| range).collect();
        let newest = |with: &[String]| {
            let fits = |v: &semver::Version| ranges.iter().chain(with).all(|r| super::sequence::accepts(r, &v.to_string()));
            offered.iter().filter(|(_, v)| fits(v)).max().map(|(_, v)| v.to_string())
        };
        Ok(newest(&on).or_else(|| newest(&[])))
    }

    /// Queues a download. The ticket must point back at our own gateway, and the file is verified
    /// against the size and hash the gateway promised before anything is unpacked.
    pub fn catalog_install(&self, ident: &str, rev: Option<&str>) -> Res<Transfer> {
        require_ident(ident)?;
        let rev = match rev {
            Some(r) => r.to_owned(),
            None => match self.index_latest(ident)? {
                Some(r) => r.rev,
                None => self.latest_rev(ident)?,
            },
        };
        // a version from the server is checked too: it becomes part of a file name and of a request path
        let rev = super::require_rev(&rev)?.to_string();
        // With the signed index in use, only a reviewed release is installed, and the file must be the one reviewed.
        let reviewed = self.index_release(ident, &rev)?;
        let base = self.gateway_base()?;
        let ticket: Ticket = serde_json::from_str(&self.gateway_get_text(&format!("mods/{ident}/versions/{rev}/download"))?)
            .map_err(|_| invalid("The server sent an unusable download ticket."))?;
        let url = Url::parse(&ticket.url).map_err(|_| invalid("The server sent an unusable download address."))?;
        if url.origin() != base.origin() {
            return Err(AppError::new(ErrorCode::Unsafe, "The download address is not on the HorizonMods server."));
        }
        if ticket.size == 0 || ticket.size > MAX_PACK_BYTES || ticket.sha256.len() != 64 || !ticket.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(invalid("The server sent unusable file details."));
        }
        if let Some(r) = &reviewed
            && (!r.archive.sha256.eq_ignore_ascii_case(&ticket.sha256) || r.archive.size != ticket.size)
        {
            return Err(AppError::new(ErrorCode::Unsafe, "The server offered a different file than the one moderators reviewed, so nothing was downloaded."));
        }
        self.queue_download(ident, &rev, url.as_str(), ticket.size, &ticket.sha256.to_ascii_lowercase())
    }

    pub(crate) fn latest_rev(&self, ident: &str) -> Res<String> {
        let detail = self.gateway_get_json(&format!("mods/{ident}"))?;
        detail
            .pointer("/versions")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|v| v.get("status").and_then(Value::as_str) == Some("published"))
            .find_map(|v| v.get("rev").and_then(Value::as_str).map(str::to_owned))
            .ok_or_else(|| not_found("This mod has no published version."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gateway_urls_are_restricted() {
        assert!(validate_gateway("https://api.example.com/v1").is_ok());
        assert!(validate_gateway("http://localhost:8787/v1").is_ok());
        assert!(validate_gateway("http://example.com/v1").is_err());
        assert!(validate_gateway("https://user:pw@example.com/v1").is_err());
        assert!(validate_gateway("file:///etc/passwd").is_err());
        assert!(validate_gateway("nonsense").is_err());
    }

    #[test]
    fn search_params_are_validated_and_encoded() {
        let q = SearchIn { q: Some("a b&c".into()), class: Some("plugin".into()), page: Some(2), ..Default::default() };
        assert_eq!(search_params(&q, true).unwrap(), "q=a+b%26c&class=plugin&page=2&nsfw=1");
        for bad in [
            SearchIn { q: Some("x".repeat(81)), ..Default::default() },
            SearchIn { class: Some("evil".into()), ..Default::default() },
            SearchIn { topic: Some("A/../b".into()), ..Default::default() },
            SearchIn { build: Some("1.0.x".into()), ..Default::default() },
            SearchIn { sort: Some("random".into()), ..Default::default() },
            SearchIn { page: Some(0), ..Default::default() },
        ] {
            assert!(search_params(&bad, false).is_err());
        }
    }
}
