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
/// When the last tick that saw the game running ran (unix seconds; 0 when the game was not running).
const LAST_TICK: &str = "playtime.tick";
/// When the play time of each mod was last sent to the server (unix seconds).
const LAST_SENT: &str = "playtime.sent";
/// How many mods are sent at once, those waiting longest first. With a tick every 30 seconds that is at most 20 a minute: the
/// server takes 40 changes a minute from one person, and ratings and comments have to fit too.
const SEND_AT_ONCE: usize = 10;
/// How often play time is sent while the game runs. The server credits at most the minutes since its last credit, so a
/// player who plays 15 minutes can rate after about 15 minutes, not only after opening the rating panel later.
const SEND_EVERY: i64 = 300;
/// A signed-in adult opening a bundle whose mods are all 18+ while they have those hidden. The words follow the ones for a single 18+ mod.
const BUNDLE_ADULT: &str = "The mods in this bundle are for people aged 18 and over. Turn on \"Show adult content in Discover\" in Settings to open it.";

/// Play time belongs to the account that played, not to the PC: each account has its own count, and a guest's play is
/// not counted (there is no one to credit it to).
fn key_for(handle: &str) -> String {
    format!("playtime.{}", handle.to_ascii_lowercase())
}

/// Seconds to add for this tick: the time since the last tick that saw the game running (ticks can come late when the
/// index refresh or the Workshop poll is slow), or one step when this is the first. A gap longer than a few steps (the
/// PC slept) counts as one step.
fn step_seconds(last: i64, now: i64) -> u64 {
    let gap = now - last;
    if last > 0 && gap > 0 && gap <= 4 * PLAY_STEP as i64 { gap as u64 } else { PLAY_STEP }
}

/// Adds `secs` to every mod that is applied.
fn add_step(times: &mut BTreeMap<String, u64>, applied: &[(String, String)], secs: u64) {
    for (ident, _) in applied.iter().filter(|(i, _)| i != super::plugin_loader::LOADER_IDENT) {
        *times.entry(ident.clone()).or_default() += secs;
    }
}

fn creator_handle(handle: &str) -> Res<()> {
    if handle.is_empty() || handle.len() > 32 || !handle.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err(invalid("That is not a creator handle."));
    }
    Ok(())
}

/// Where a follow is set: a mod is named owner/name, a creator by the handle alone.
fn follow_path(target: &str) -> Res<String> {
    if target.contains('/') {
        require_ident(target)?;
        return Ok(format!("mods/{target}/follow"));
    }
    creator_handle(target)?;
    Ok(format!("creators/{target}/follow"))
}

/// The name part of one of your own idents, safe to put in a path.
fn own_name(ident: &str) -> Res<&str> {
    require_ident(ident)?;
    ident.split_once('/').map(|(_, slug)| slug).ok_or_else(|| invalid("The id must be owner/name."))
}

fn comment_id(id: &str) -> Res<()> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return Err(invalid("That is not a comment id."));
    }
    Ok(())
}

impl Backend {
    /// Called on every background tick: while the game runs with mods applied, each applied mod gains the time since the
    /// last tick, for the signed-in account. Every few minutes the counts are sent to the server.
    pub(crate) fn count_playtime(&self) {
        let now = self.deps.clock.now_unix();
        if !self.is_game_running() {
            let _ = self.set_kv_json(LAST_TICK, &0i64);
            return;
        }
        let last: i64 = self.kv_json(LAST_TICK).unwrap_or(0);
        let _ = self.set_kv_json(LAST_TICK, &now);
        let Some(handle) = self.handle() else { return };
        let Ok(i) = self.active_install() else { return };
        let d = Deployer::new(&i.raw.root, &self.dirs.state, Box::new(self.running_probe()), Arc::clone(&self.deps.clock));
        let Ok(LedgerState::Applied { mods, .. }) = d.state() else { return };
        let mut times: BTreeMap<String, u64> = self.kv_json(&key_for(&handle)).unwrap_or_default();
        add_step(&mut times, &mods, step_seconds(last, now));
        let _ = self.set_kv_json(&key_for(&handle), &times);
        self.send_playtime_of(&mods, SEND_EVERY, SEND_AT_ONCE);
    }

    /// After a session ends. What does not fit goes with the next one: this PC keeps the count.
    pub(crate) fn send_playtime_for(&self, mods: &[(String, String)]) {
        self.send_playtime_of(mods, 0, 2 * SEND_AT_ONCE);
    }

    /// Sends the play time of at most `most` of these mods that were not sent in the last `every` seconds.
    fn send_playtime_of(&self, mods: &[(String, String)], every: i64, most: usize) {
        let now = self.deps.clock.now_unix();
        let mut sent: BTreeMap<String, i64> = self.kv_json(LAST_SENT).unwrap_or_default();
        sent.retain(|ident, _| mods.iter().any(|(i, _)| i == ident));
        let last = |ident: &str| sent.get(ident).copied().unwrap_or(0);
        // The wait starts once something was sent, so the first minute goes out at once.
        let mut due: Vec<&String> = mods.iter().map(|(i, _)| i).filter(|i| *i != super::plugin_loader::LOADER_IDENT && self.played_minutes(i) > 0 && super::time::due(last(i), now, every)).collect();
        due.sort_by_key(|i| last(i));
        due.truncate(most);
        for ident in due {
            self.send_playtime(ident);
            sent.insert(ident.clone(), now);
        }
        let _ = self.set_kv_json(LAST_SENT, &sent);
    }

    pub(crate) fn played_minutes(&self, ident: &str) -> u64 {
        let Some(handle) = self.handle() else { return 0 };
        self.kv_json::<BTreeMap<String, u64>>(&key_for(&handle)).and_then(|t| t.get(ident).copied()).unwrap_or(0) / 60
    }

    pub(crate) fn signed_in(&self) -> Res<String> {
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

    /// The public sets of mods, newest first, a page at a time.
    pub fn catalog_bundles(&self, page: u32) -> Res<Value> {
        let adult = if self.stored_settings().nsfw { "&nsfw=1" } else { "" };
        self.gateway_get_json(&format!("bundles?page={}{adult}", page.clamp(1, 1000)))
    }

    /// A shared set of mods, by its code. 18+ mods are in it only for an adult who shows them; the server decides.
    pub fn catalog_bundle(&self, code: &str) -> Res<Value> {
        let code = super::deeplink::share_code(code)?;
        if self.stored_settings().nsfw {
            return self.gateway_get_json(&format!("bundles/{code}?nsfw=1"));
        }
        match self.gateway_get_json(&format!("bundles/{code}")) {
            // The server hides a bundle of only 18+ mods from anyone who does not show them. A signed-in adult who has
            // them hidden asks once more with them shown: if it is there now, the setting is what stands in the way. For
            // anyone else (a guest, someone under 18) it stays "no such bundle", and the server would say so again.
            Err(e) if e.code == hz_kernel::ErrorCode::NotFound && self.may_use_adult_mods() => {
                match self.gateway_get_json(&format!("bundles/{code}?nsfw=1")) {
                    Ok(_) => Err(invalid(BUNDLE_ADULT)),
                    Err(_) => Err(e),
                }
            }
            other => other,
        }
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
        if avatar.is_some_and(|a| !["auto", "none", "upload"].contains(&a)) || banner.is_some_and(|b| !["theme", "upload", "fluxer"].contains(&b)) {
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

    /// Follows a creator ("tidewater") or one mod ("tidewater/harbor-radio"): new releases then show up in the alerts.
    pub fn catalog_follow(&self, target: &str) -> Res<()> {
        let path = follow_path(target)?;
        let token = self.signed_in()?;
        self.gateway(ApiRequest::json("POST", String::new(), &json!({})).with_token(Some(token)), &path)?;
        Ok(())
    }

    /// Stops following a creator or a mod.
    pub fn catalog_unfollow(&self, target: &str) -> Res<()> {
        let path = follow_path(target)?;
        let token = self.signed_in()?;
        self.gateway(ApiRequest::json("DELETE", String::new(), &json!({})).with_token(Some(token)), &path)?;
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
    pub fn catalog_comments(&self, ident: &str, page: u32, bugs: bool) -> Res<Value> {
        require_ident(ident)?;
        if !(1..=1000).contains(&page) {
            return Err(invalid("Page out of range."));
        }
        let query = [bugs.then(|| "bugs=1".to_owned()), (page > 1).then(|| format!("page={page}"))].into_iter().flatten().collect::<Vec<_>>().join("&");
        let query = if query.is_empty() { query } else { format!("?{query}") };
        let got = self.gateway_get_json(&format!("mods/{ident}/comments{query}"))?;
        let items = got.get("items").cloned().unwrap_or_else(|| json!([]));
        // a server that does not say if there is more sends full pages of 50 until the last one
        let full = items.as_array().is_some_and(|i| i.len() >= 50);
        let next = got.get("next").cloned().unwrap_or_else(|| if full { json!(page + 1) } else { Value::Null });
        let closed = got.get("closed").and_then(Value::as_bool).unwrap_or(false);
        let mut page = json!({ "items": items, "next": next, "closed": closed });
        if let Some(counts) = got.get("counts") {
            page["counts"] = counts.clone();
        }
        // only a server that knows bug reports says who may mark them: the app offers them by this
        if let Some(can) = got.get("canSolve").and_then(Value::as_bool) {
            page["canSolve"] = json!(can);
        }
        Ok(page)
    }

    /// Names that start with what was typed after "@", with their pictures. Signed-in people only.
    pub fn catalog_people(&self, q: &str) -> Res<Value> {
        let q = q.to_ascii_lowercase();
        if !(2..=40).contains(&q.len()) || !q.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(invalid("Type at least two letters of the name."));
        }
        self.signed_in()?;
        Ok(self.gateway_get_json(&format!("people?q={q}"))?.get("items").cloned().unwrap_or_else(|| json!([])))
    }

    pub fn catalog_comment_add(&self, ident: &str, body: &str, parent: Option<&str>, bug: bool, details: Option<&str>) -> Res<Value> {
        require_ident(ident)?;
        let token = self.signed_in()?;
        let mut sent = json!({ "body": body.trim() });
        if let Some(parent) = parent {
            comment_id(parent)?;
            sent["parentId"] = json!(parent);
        } else if bug {
            sent["bug"] = json!(true);
            if let Some(details) = details.map(str::trim).filter(|d| !d.is_empty()) {
                sent["details"] = json!(details);
            }
        }
        let req = ApiRequest::json("POST", String::new(), &sent).with_token(Some(token));
        let text = self.gateway(req, &format!("mods/{ident}/comments"))?;
        serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))
    }

    /// Marks a bug report fixed, or open again. The server says who may.
    pub fn catalog_comment_solved(&self, id: &str, solved: bool, rev: Option<&str>) -> Res<()> {
        let token = self.signed_in()?;
        comment_id(id)?;
        let mut body = json!({ "solved": solved });
        if let Some(rev) = rev {
            body["rev"] = json!(rev);
        }
        self.gateway(ApiRequest::json("PUT", String::new(), &body).with_token(Some(token)), &format!("comments/{id}/solved"))?;
        Ok(())
    }

    /// What a mod's creator or co-author does to a comment: `hidden` or `pinned` (true or false), or a bug report's `state`.
    /// The server says who may.
    pub fn catalog_comment_mark(&self, id: &str, what: &str, value: &Value) -> Res<()> {
        let token = self.signed_in()?;
        comment_id(id)?;
        let fits = match what {
            "hidden" | "pinned" => value.is_boolean(),
            "state" => value.as_str().is_some_and(|v| ["", "need_info", "wontfix", "duplicate"].contains(&v)),
            _ => false,
        };
        if !fits {
            return Err(invalid("That cannot be done to a comment."));
        }
        let mut body = serde_json::Map::new();
        body.insert(what.to_owned(), value.clone());
        self.gateway(ApiRequest::json("PUT", String::new(), &Value::Object(body)).with_token(Some(token)), &format!("comments/{id}/{what}"))?;
        Ok(())
    }

    /// The names of creators, for suggesting one to invite.
    pub fn workshop_creators(&self) -> Res<Value> {
        let mut names: Vec<Value> = Vec::new();
        // the list comes a page at a time; ten pages are plenty to suggest from
        for page in 1..=10 {
            let got = self.gateway_get_json(&format!("creators?page={page}"))?;
            let Some(items) = got["items"].as_array().filter(|i| !i.is_empty()) else { break };
            names.extend(items.iter().filter_map(|c| c.get("handle").cloned()));
            if names.len() as u64 >= got["total"].as_u64().unwrap_or(0) {
                break;
            }
        }
        Ok(json!(names))
    }

    /// The co-authors of your own mod.
    pub fn workshop_team(&self, ident: &str) -> Res<Value> {
        let token = self.signed_in()?;
        let slug = own_name(ident)?;
        let text = self.gateway(ApiRequest::get(String::new()).with_token(Some(token)), &format!("creator/projects/{slug}/team"))?;
        serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))
    }

    pub fn workshop_team_set(&self, ident: &str, handle: &str, on: bool) -> Res<()> {
        let token = self.signed_in()?;
        let slug = own_name(ident)?;
        // it becomes part of a request path
        let handle = handle.trim().trim_start_matches('@');
        if handle.is_empty() || handle.len() > 40 || !handle.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err(invalid("That is not a creator name."));
        }
        let req = ApiRequest::json(if on { "PUT" } else { "DELETE" }, String::new(), &json!({})).with_token(Some(token));
        self.gateway(req, &format!("creator/projects/{slug}/team/{handle}"))?;
        Ok(())
    }

    /// You have read the comments of a mod you own or co-author.
    pub fn workshop_comments_seen(&self, ident: &str) -> Res<()> {
        let token = self.signed_in()?;
        require_ident(ident)?;
        self.gateway(ApiRequest::json("POST", String::new(), &json!({})).with_token(Some(token)), &format!("creator/seen/{ident}"))?;
        Ok(())
    }

    /// Totals (downloads, followers, ratings) for a mod you own or co-author.
    pub fn workshop_stats(&self, ident: &str) -> Res<Value> {
        let token = self.signed_in()?;
        require_ident(ident)?;
        let text = self.gateway(ApiRequest::get(String::new()).with_token(Some(token)), &format!("creator/stats/{ident}"))?;
        serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))
    }

    /// Other people's mods you were invited to help with.
    pub fn team_list(&self) -> Res<Value> {
        let token = self.signed_in()?;
        let text = self.gateway(ApiRequest::get(String::new()).with_token(Some(token)), "creator/team")?;
        serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))
    }

    /// Accepts an invitation; `false` declines it, or leaves.
    pub fn team_answer(&self, ident: &str, accept: bool) -> Res<()> {
        let token = self.signed_in()?;
        require_ident(ident)?;
        let req = ApiRequest::json(if accept { "PUT" } else { "DELETE" }, String::new(), &json!({})).with_token(Some(token));
        self.gateway(req, &format!("creator/team/{ident}"))?;
        Ok(())
    }

    pub fn team_describe(&self, ident: &str, text: &str) -> Res<()> {
        let token = self.signed_in()?;
        require_ident(ident)?;
        self.gateway(ApiRequest::json("PATCH", String::new(), &json!({ "description": text })).with_token(Some(token)), &format!("creator/team/{ident}"))?;
        Ok(())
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

    /// Likes a comment or takes the like back, as `{ likes, liked }`.
    pub fn catalog_comment_like(&self, id: &str, on: bool) -> Res<Value> {
        let token = self.signed_in()?;
        comment_id(id)?;
        let req = ApiRequest::json(if on { "PUT" } else { "DELETE" }, String::new(), &json!({})).with_token(Some(token));
        let text = self.gateway(req, &format!("comments/{id}/like"))?;
        serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))
    }

    /// "I recommend this mod", as `{ count, mine, own }`. With `on` it is set or taken back first.
    pub fn catalog_recommend(&self, ident: &str, on: Option<bool>) -> Res<Value> {
        require_ident(ident)?;
        let path = format!("mods/{ident}/recommend");
        let Some(on) = on else { return self.gateway_get_json(&path) };
        let req = ApiRequest::json(if on { "PUT" } else { "DELETE" }, String::new(), &json!({})).with_token(Some(self.signed_in()?));
        let text = self.gateway(req, &path)?;
        serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))
    }

    /// Which notices about comments, likes and ratings the person wants, as `{ level }`. With `level` it is changed.
    pub fn catalog_notice_level(&self, level: Option<&str>) -> Res<Value> {
        let token = self.signed_in()?;
        let req = match level {
            None => ApiRequest::json("GET", String::new(), &json!({})),
            Some(level @ ("all" | "important" | "off")) => ApiRequest::json("PUT", String::new(), &json!({ "level": level })),
            Some(_) => return Err(invalid("No such notification level.")),
        };
        let text = self.gateway(req.with_token(Some(token)), "me/social-notices")?;
        serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))
    }

    /// `kind` is mod, comment, user or bundle; the server checks the target exists.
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
    fn a_follow_goes_to_the_creator_or_to_the_mod() {
        assert_eq!(follow_path("tidewater").unwrap(), "creators/tidewater/follow");
        assert_eq!(follow_path("tidewater/harbor-radio").unwrap(), "mods/tidewater/harbor-radio/follow");
        for bad in ["", "/", "tidewater/", "tidewater/harbor/radio", "../me", "tidewater/../me", "a?b"] {
            assert!(follow_path(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_applied_mods_gain_time_and_it_adds_up() {
        let mut t = BTreeMap::new();
        add_step(&mut t, &[("a/x".into(), "1.0.0".into()), ("b/y".into(), "2.0.0".into())], PLAY_STEP);
        add_step(&mut t, &[("a/x".into(), "1.0.0".into())], PLAY_STEP);
        assert_eq!(t.get("a/x"), Some(&(2 * PLAY_STEP)));
        assert_eq!(t.get("b/y"), Some(&PLAY_STEP));
        assert_eq!(t.get("c/z"), None);
    }

    #[test]
    fn a_late_tick_counts_the_time_that_went_by_and_a_long_gap_counts_one_step() {
        assert_eq!(step_seconds(0, 1_000), PLAY_STEP, "the first tick of a session");
        assert_eq!(step_seconds(1_000, 1_030), 30);
        assert_eq!(step_seconds(1_000, 1_075), 75, "a slow index refresh delayed this tick");
        assert_eq!(step_seconds(1_000, 1_000 + 4 * PLAY_STEP as i64 + 1), PLAY_STEP, "the PC slept");
        assert_eq!(step_seconds(1_000, 990), PLAY_STEP, "the clock went back");
        // a 125-second session with ticks 45 s apart (issue 74): about the time played, not 60 s
        let mut total = 0;
        let mut last = 0;
        for t in [10, 55, 100, 125] {
            total += step_seconds(last, t);
            last = t;
        }
        assert_eq!(total, 30 + 45 + 45 + 25);
    }

    #[test]
    fn play_time_is_kept_per_account() {
        assert_eq!(key_for("Ann"), "playtime.ann");
        assert_ne!(key_for("ann"), key_for("bob"));
    }
}
