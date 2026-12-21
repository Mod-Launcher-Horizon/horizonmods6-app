//! Comments, ratings and the minutes a player has had each mod applied in a running game.
use super::api::ApiRequest;
use super::{require_ident, Backend, Res};
use crate::error::invalid;
use hz_apply::{Deployer, LedgerState};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

/// How often `count_playtime` runs (the background tick), in seconds.
pub(crate) const PLAY_STEP: u64 = 30;
const KEY: &str = "playtime";

/// Adds one step to every mod that is applied.
fn add_step(times: &mut BTreeMap<String, u64>, applied: &[(String, String)]) {
    for (ident, _) in applied.iter().filter(|(i, _)| i != super::plugin_loader::LOADER_IDENT) {
        *times.entry(ident.clone()).or_default() += PLAY_STEP;
    }
}

fn creator_handle(handle: &str) -> Res<()> {
    if handle.is_empty() || handle.len() > 32 || !handle.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err(invalid("That is not a creator handle."));
    }
    Ok(())
}

fn comment_id(id: &str) -> Res<()> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return Err(invalid("That is not a comment id."));
    }
    Ok(())
}

impl Backend {
    /// Called on every background tick: while the game runs with mods applied, each applied mod gets one more step.
    pub(crate) fn count_playtime(&self) {
        if !self.is_game_running() {
            return;
        }
        let Ok(i) = self.active_install() else { return };
        let d = Deployer::new(&i.raw.root, &self.dirs.state, Box::new(self.running_probe()), Arc::clone(&self.deps.clock));
        let Ok(LedgerState::Applied { mods, .. }) = d.state() else { return };
        let mut times: BTreeMap<String, u64> = self.kv_json(KEY).unwrap_or_default();
        add_step(&mut times, &mods);
        let _ = self.set_kv_json(KEY, &times);
    }

    pub(crate) fn played_minutes(&self, ident: &str) -> u64 {
        self.kv_json::<BTreeMap<String, u64>>(KEY).and_then(|t| t.get(ident).copied()).unwrap_or(0) / 60
    }

    fn signed_in(&self) -> Res<String> {
        self.token().ok_or_else(|| invalid("Sign in to do this."))
    }

    /// Tells the server what this app counted, so it can decide whether a rating is allowed. Failing is fine: the server keeps what it had.
    fn send_playtime(&self, ident: &str) {
        let (Some(token), minutes) = (self.token(), self.played_minutes(ident)) else { return };
        if minutes > 0 {
            let req = ApiRequest::json("PUT", String::new(), &json!({ "minutes": minutes })).with_token(Some(token));
            let _ = self.gateway(req, &format!("mods/{ident}/playtime"));
        }
    }

    /// Average, count, my stars, my minutes and how many are needed. `minutes` is the larger of what the server has and what this app counted.
    pub fn catalog_rating(&self, ident: &str) -> Res<Value> {
        require_ident(ident)?;
        self.send_playtime(ident);
        self.gateway_get_json(&format!("mods/{ident}/ratings"))
    }

    pub fn catalog_rate(&self, ident: &str, stars: u8) -> Res<Value> {
        require_ident(ident)?;
        let token = self.signed_in()?;
        self.send_playtime(ident);
        let req = ApiRequest::json("POST", String::new(), &json!({ "stars": stars })).with_token(Some(token));
        let text = self.gateway(req, &format!("mods/{ident}/ratings"))?;
        serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))
    }

    /// A creator's public profile: followers, installs and their published mods. A person who is not a creator has none (not found).
    pub fn catalog_creator(&self, handle: &str) -> Res<Value> {
        creator_handle(handle)?;
        self.gateway_get_json(&format!("creators/{handle}"))
    }

    /// Sets the one line under the person's name on their public profile (up to 160 characters).
    pub fn account_bio(&self, bio: &str) -> Res<String> {
        let bio = bio.trim();
        if bio.chars().count() > 160 {
            return Err(invalid("A profile line is at most 160 characters."));
        }
        let token = self.signed_in()?;
        self.gateway(ApiRequest::json("PUT", String::new(), &json!({ "bio": bio })).with_token(Some(token)), "me/bio")?;
        Ok(bio.to_owned())
    }

    /// How the person's profile looks to others and which source each image uses.
    pub fn account_look(&self) -> Res<Value> {
        let token = self.signed_in()?;
        let text = self.gateway(ApiRequest::json("GET", String::new(), &json!({})).with_token(Some(token)), "me/look")?;
        serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))
    }

    /// Picture source (auto: the Fluxer picture, none: a letter, upload: an image sent from the website), banner source and banner theme (t1 to t12, empty for the default).
    pub fn account_set_look(&self, avatar: Option<&str>, banner: Option<&str>, theme: Option<&str>) -> Res<Value> {
        if avatar.is_some_and(|a| !["auto", "none", "upload"].contains(&a)) || banner.is_some_and(|b| !["theme", "upload"].contains(&b)) {
            return Err(invalid("That is not a picture or banner choice."));
        }
        if theme.is_some_and(|t| !t.is_empty() && !(t.starts_with('t') && t[1..].parse::<u8>().is_ok_and(|n| (1..=12).contains(&n)))) {
            return Err(invalid("That is not a banner theme."));
        }
        let token = self.signed_in()?;
        let body = json!({ "avatar": avatar, "banner": banner, "theme": theme });
        let body = Value::Object(body.as_object().into_iter().flatten().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k.clone(), v.clone())).collect());
        let text = self.gateway(ApiRequest::json("PUT", String::new(), &body).with_token(Some(token)), "me/look")?;
        serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))
    }

    /// Sends the person's own picture or banner (PNG, JPEG or WebP, already shrunk; the server checks the bytes again). Creators and staff only.
    pub fn account_image(&self, kind: &str, data_b64: &str) -> Res<Value> {
        let cap = match kind {
            "avatar" => 150_000,
            "banner" => 450_000,
            _ => return Err(invalid("That is not a picture or banner.")),
        };
        let bytes = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, data_b64).map_err(|_| invalid("That image could not be read."))?;
        if bytes.is_empty() || bytes.len() > cap {
            return Err(invalid("That image is too large. Pick a smaller one."));
        }
        let token = self.signed_in()?;
        let text = self.gateway(ApiRequest::raw("PUT", bytes).with_token(Some(token)), &format!("me/image/{kind}"))?;
        serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))
    }

    /// Takes the own picture or banner away again.
    pub fn account_image_remove(&self, kind: &str) -> Res<Value> {
        if kind != "avatar" && kind != "banner" {
            return Err(invalid("That is not a picture or banner."));
        }
        let token = self.signed_in()?;
        let text = self.gateway(ApiRequest::json("DELETE", String::new(), &json!({})).with_token(Some(token)), &format!("me/image/{kind}"))?;
        serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))
    }

    /// Follows a creator: their new mods and updates then show up in the alerts.
    pub fn catalog_follow(&self, handle: &str) -> Res<()> {
        creator_handle(handle)?;
        let token = self.signed_in()?;
        self.gateway(ApiRequest::json("POST", String::new(), &json!({})).with_token(Some(token)), &format!("creators/{handle}/follow"))?;
        Ok(())
    }

    /// Stops following a creator.
    pub fn catalog_unfollow(&self, handle: &str) -> Res<()> {
        creator_handle(handle)?;
        let token = self.signed_in()?;
        self.gateway(ApiRequest::json("DELETE", String::new(), &json!({})).with_token(Some(token)), &format!("creators/{handle}/follow"))?;
        Ok(())
    }

    /// The creators and mods the signed-in person follows.
    pub fn catalog_following(&self) -> Res<Value> {
        let token = self.signed_in()?;
        let text = self.gateway(ApiRequest::json("GET", String::new(), &json!({})).with_token(Some(token)), "me/following")?;
        serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))
    }

    /// Releases from the creators and mods the person follows (the server keeps them 30 days and hides 18+ ones from non-adults).
    pub fn catalog_notes(&self) -> Res<Value> {
        let token = self.signed_in()?;
        let text = self.gateway(ApiRequest::json("GET", String::new(), &json!({})).with_token(Some(token)), "me/notifications")?;
        serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))
    }

    /// Marks some alerts as read, or all of them when `ids` is empty.
    pub fn catalog_notes_read(&self, ids: &[String]) -> Res<()> {
        let token = self.signed_in()?;
        if ids.len() > 100 || ids.iter().any(|i| i.is_empty() || i.len() > 40) {
            return Err(invalid("Too many or malformed alerts."));
        }
        let body = if ids.is_empty() { json!({}) } else { json!({ "ids": ids }) };
        self.gateway(ApiRequest::json("POST", String::new(), &body).with_token(Some(token)), "me/notifications/read")?;
        Ok(())
    }

    /// A page of comments, newest first, as `{ items, next }`; `next` is the page with older ones, or null.
    pub fn catalog_comments(&self, ident: &str, page: u32) -> Res<Value> {
        require_ident(ident)?;
        if !(1..=1000).contains(&page) {
            return Err(invalid("Page out of range."));
        }
        let query = if page > 1 { format!("?page={page}") } else { String::new() };
        let got = self.gateway_get_json(&format!("mods/{ident}/comments{query}"))?;
        let items = got.get("items").cloned().unwrap_or_else(|| json!([]));
        // a server that does not say if there is more sends full pages of 50 until the last one
        let full = items.as_array().is_some_and(|i| i.len() >= 50);
        let next = got.get("next").cloned().unwrap_or_else(|| if full { json!(page + 1) } else { Value::Null });
        Ok(json!({ "items": items, "next": next }))
    }

    pub fn catalog_comment_add(&self, ident: &str, body: &str) -> Res<Value> {
        require_ident(ident)?;
        let token = self.signed_in()?;
        let req = ApiRequest::json("POST", String::new(), &json!({ "body": body.trim() })).with_token(Some(token));
        let text = self.gateway(req, &format!("mods/{ident}/comments"))?;
        serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))
    }

    pub fn catalog_comment_edit(&self, id: &str, body: &str) -> Res<Value> {
        let token = self.signed_in()?;
        comment_id(id)?;
        let req = ApiRequest::json("PATCH", String::new(), &json!({ "body": body.trim() })).with_token(Some(token));
        let text = self.gateway(req, &format!("comments/{id}"))?;
        serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))
    }

    /// Your own comment, or any when the server knows you as staff; the server decides.
    pub fn catalog_comment_delete(&self, id: &str) -> Res<()> {
        let token = self.signed_in()?;
        comment_id(id)?;
        self.gateway(ApiRequest::json("DELETE", String::new(), &json!({})).with_token(Some(token)), &format!("comments/{id}"))?;
        Ok(())
    }

    /// `kind` is mod, comment or user; the server checks the target exists.
    pub fn catalog_report(&self, kind: &str, target: &str, reason: &str, detail: &str) -> Res<()> {
        let token = self.signed_in()?;
        let body = json!({ "kind": kind, "target": target, "reason": reason, "detail": detail.trim() });
        self.gateway(ApiRequest::json("POST", String::new(), &body).with_token(Some(token)), "reports")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_applied_mods_gain_time_and_it_adds_up() {
        let mut t = BTreeMap::new();
        add_step(&mut t, &[("a/x".into(), "1.0.0".into()), ("b/y".into(), "2.0.0".into())]);
        add_step(&mut t, &[("a/x".into(), "1.0.0".into())]);
        assert_eq!(t.get("a/x"), Some(&(2 * PLAY_STEP)));
        assert_eq!(t.get("b/y"), Some(&PLAY_STEP));
        assert_eq!(t.get("c/z"), None);
    }
}
