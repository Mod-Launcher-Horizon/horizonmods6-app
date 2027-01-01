//! Loadouts: named sets of enabled mods, their order and options, per game.
use super::api::ApiRequest;
use super::dto::{LeftOut, Loadout, SharedCode, SharedLoadout};
use super::paths::{existing_file, new_file, write_atomic};
use super::time::iso_utc;
use super::{Backend, Res};
use crate::error::{invalid, not_found};
use hz_vault::{Entry, Source, VaultError};
use serde_json::{json, Map, Value};

const MAX_LOADOUT_FILE: u64 = 1024 * 1024;
/// The longest loadout name, in characters, however it was made (created, duplicated or imported).
const NAME_MAX: usize = 60;
/// The most mods the server takes in one share; it keeps the first 30 that are published.
const SHARE_MAX: usize = 200;
const OVER_WHY: &str = "a shared loadout holds 30 mods";

/// A name from a file, without what would break the line or turn the text around.
fn plain_name(name: &str) -> String {
    let odd = |c: char| c.is_control() || matches!(c, '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}');
    name.chars().filter(|c| !odd(*c)).collect::<String>().trim().to_owned()
}

/// The text of a file, also when an editor or PowerShell saved it again as UTF-16. Every loadout file starts with a plain "{", so
/// without a mark in front the zero beside it tells which half comes first.
fn text_of(bytes: &[u8]) -> Option<String> {
    let unit: fn([u8; 2]) -> u16 = match bytes {
        [0xff, 0xfe, ..] | [1..=255, 0, ..] => u16::from_le_bytes,
        [0xfe, 0xff, ..] | [0, 1..=255, ..] => u16::from_be_bytes,
        _ => return String::from_utf8(bytes.to_vec()).ok(),
    };
    let (pairs, rest) = bytes.as_chunks::<2>();
    let units: Vec<u16> = pairs.iter().map(|p| unit(*p)).collect();
    String::from_utf16(&units).ok().filter(|_| rest.is_empty())
}

/// `base` followed by `suffix`, shortened so the whole name fits in NAME_MAX characters.
fn fit_name(base: &str, suffix: &str) -> String {
    let room = NAME_MAX.saturating_sub(suffix.chars().count());
    let cut: String = base.trim().chars().take(room).collect();
    format!("{}{suffix}", cut.trim_end())
}
const PLACEHOLDER_GAME: &str = "(no game)";

fn name_taken(e: VaultError) -> hz_kernel::AppError {
    match e {
        VaultError::Conflict(_) => invalid("A loadout with that name already exists."),
        e => e.into(),
    }
}

impl Backend {
    /// The vault row loadouts hang off: the active install, or a stand-in so the library works before a game is found.
    pub(crate) fn game_row_id(&self) -> Res<i64> {
        if let Ok(i) = self.active_install() {
            return Ok(i.vault_id);
        }
        let v = self.vault();
        Ok(match v.games()?.into_iter().find(|g| g.root == PLACEHOLDER_GAME) {
            Some(g) => g.id,
            None => v.add_game(PLACEHOLDER_GAME, "none", None)?.id,
        })
    }

    pub(crate) fn active_loadout(&self) -> Res<hz_vault::Loadout> {
        let gid = self.game_row_id()?;
        let key = format!("loadout.active.{gid}");
        // One lock for the look and the create: the first screen asks from several threads at once.
        let v = self.vault();
        let all = v.loadouts(gid)?;
        let wanted = v.setting(&key).ok().flatten().and_then(|s| s.parse::<i64>().ok());
        if let Some(l) = all.iter().find(|l| Some(l.id) == wanted).or(all.first()) {
            if Some(l.id) != wanted {
                v.set_setting(&key, &l.id.to_string())?;
            }
            return Ok(l.clone());
        }
        let l = v.create_loadout(gid, "Default")?;
        v.set_setting(&key, &l.id.to_string())?;
        Ok(l)
    }

    pub(crate) fn touch_loadout(&self, id: i64) -> Res<()> {
        self.set_kv(&format!("loadout.updated.{id}"), &self.now().to_string())
    }

    fn loadout_dto(&self, l: &hz_vault::Loadout, active: i64) -> Res<Loadout> {
        let updated = self.kv(&format!("loadout.updated.{}", l.id)).and_then(|s| s.parse().ok()).unwrap_or_else(|| self.now());
        let entries = self.vault().entries(l.id)?;
        let installed = self.installed_revs()?;
        let (on, missing): (Vec<_>, Vec<_>) = entries.iter().filter(|e| e.enabled).partition(|e| installed.contains_key(&e.ident));
        let revoked_pins = entries
            .iter()
            .filter_map(|e| e.pinned_rev.as_ref().filter(|r| self.revocation_reason(&e.ident, r).is_some()).map(|r| format!("{} {r}", e.ident)))
            .collect();
        Ok(Loadout {
            id: l.id.to_string(),
            name: l.name.clone(),
            active: l.id == active,
            enabled_count: on.len(),
            updated_at: iso_utc(updated),
            missing: missing.into_iter().map(|e| e.ident.clone()).collect(),
            revoked_pins,
            dropped_pins: Vec::new(),
            dropped_options: Vec::new(),
        })
    }

    fn loadout_by_id(&self, id: &str) -> Res<hz_vault::Loadout> {
        let id: i64 = id.parse().map_err(|_| not_found("No such loadout."))?;
        let l = self.vault().loadout(id).map_err(|_| not_found("No such loadout."))?;
        // Never touch another game's loadouts.
        if l.game_id != self.game_row_id()? {
            return Err(not_found("No such loadout."));
        }
        Ok(l)
    }

    /// A shared loadout may pin a version that was revoked since (or was never safe): the pin would never be used, so
    /// it is dropped and the newest safe version runs. Returns what was dropped, for the player.
    fn drop_revoked_pins(&self, id: i64) -> Res<Vec<String>> {
        let mut entries = self.vault().entries(id)?;
        let mut dropped = Vec::new();
        for e in entries.iter_mut() {
            let Some(rev) = e.pinned_rev.clone() else { continue };
            if let Some(reason) = self.revocation_reason(&e.ident, &rev) {
                dropped.push(format!("{} {rev} ({reason})", e.ident));
                e.pinned_rev = None;
            }
        }
        if !dropped.is_empty() {
            self.vault().set_entries(id, &entries)?;
        }
        Ok(dropped)
    }

    /// A shared loadout's options are whatever its author wrote. Each one is checked against the pack of the version that would run,
    /// as a change in the Garage is; what fails, and every option of a mod that is not installed (nothing to check it against), is dropped.
    /// Returns the mods that lost at least one.
    fn drop_unchecked_options(&self, id: i64) -> Res<Vec<String>> {
        let mut lost = Vec::new();
        let installed = self.installed_revs()?;
        let mut entries = self.vault().entries(id)?;
        for e in entries.iter_mut() {
            let manifest = installed.get(&e.ident).and_then(|revs| Self::effective_rev(e, revs)).and_then(|rev| self.manifest_of(&e.ident, &rev));
            let given = std::mem::replace(&mut e.tunables, Value::Object(Map::new()));
            let before = given.as_object().map_or(0, Map::len);
            if let (Some(m), Some(given)) = (manifest, given.as_object()) {
                let kept: Map<String, Value> = given.iter().filter_map(|(k, v)| super::library::check_tunable(&m, k, v.clone()).ok().map(|v| (k.clone(), v))).collect();
                e.tunables = Value::Object(kept);
            }
            if e.tunables.as_object().map_or(0, Map::len) < before {
                lost.push(e.ident.clone());
            }
        }
        self.vault().set_entries(id, &entries)?;
        Ok(lost)
    }

    pub fn loadouts_list(&self) -> Res<Vec<Loadout>> {
        let active = self.active_loadout()?.id;
        self.active_entries()?;
        let gid = self.game_row_id()?;
        let all = self.vault().loadouts(gid)?;
        all.iter().map(|l| self.loadout_dto(l, active)).collect()
    }

    pub fn loadouts_create(&self, name: &str) -> Res<Loadout> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > NAME_MAX {
            return Err(invalid("Give the loadout a name (up to 60 characters)."));
        }
        let gid = self.game_row_id()?;
        let l = self.vault().create_loadout(gid, name).map_err(name_taken)?;
        self.touch_loadout(l.id)?;
        self.loadout_dto(&l, self.active_loadout()?.id)
    }

    pub fn loadouts_rename(&self, id: &str, name: &str) -> Res<Loadout> {
        let l = self.loadout_by_id(id)?;
        let name = name.trim();
        if name.is_empty() || name.chars().count() > NAME_MAX {
            return Err(invalid("Give the loadout a name (up to 60 characters)."));
        }
        self.vault().rename_loadout(l.id, name).map_err(name_taken)?;
        self.touch_loadout(l.id)?;
        let renamed = self.loadout_by_id(id)?;
        self.loadout_dto(&renamed, self.active_loadout()?.id)
    }

    pub fn loadouts_duplicate(&self, id: &str) -> Res<Loadout> {
        let src = self.loadout_by_id(id)?;
        let copy = (1..50)
            .find_map(|n| {
                let name = if n == 1 { fit_name(&src.name, " copy") } else { fit_name(&src.name, &format!(" copy {n}")) };
                match self.vault().duplicate_loadout(src.id, &name) {
                    Err(VaultError::Conflict(_)) => None,
                    other => Some(other),
                }
            })
            .ok_or_else(|| invalid("Too many copies of this loadout already."))??;
        self.touch_loadout(copy.id)?;
        self.hold_in_copy(src.id, copy.id)?;
        if let Some(locked) = self.kv(&Self::locked_key(src.id)) {
            self.set_kv(&Self::locked_key(copy.id), &locked)?;
        }
        self.loadout_dto(&copy, self.active_loadout()?.id)
    }

    pub fn loadouts_remove(&self, id: &str) -> Res<()> {
        let l = self.loadout_by_id(id)?;
        if l.id == self.active_loadout()?.id {
            return Err(invalid("Switch to another loadout before deleting the active one."));
        }
        self.vault().delete_loadout(l.id)?;
        // the next new loadout may get the same number: it starts with nothing of this one
        self.set_kv_json(&Self::locked_key(l.id), &Vec::<String>::new())?;
        self.forget_held(l.id)
    }

    pub fn loadouts_activate(&self, id: &str) -> Res<()> {
        self.require_game_stopped()?;
        let l = self.loadout_by_id(id)?;
        self.set_kv(&format!("loadout.active.{}", l.game_id), &l.id.to_string())?;
        // 18+ mods stay off for anyone not known to be 18 or older, in this loadout as in the others
        self.hold_adult_mods();
        Ok(())
    }

    /// Shares what the loadout has switched on as a bundle that opens by its code and is not listed. Only published
    /// mods go in; every other one is named with the reason. Versions, options and order pins stay here.
    pub fn loadouts_share(&self, id: &str) -> Res<SharedLoadout> {
        let l = self.loadout_by_id(id)?;
        let token = self.signed_in()?;
        let entries = self.vault().entries(l.id)?;
        let installed = self.installed_revs()?;
        let sources = self.vault().installed()?;
        let mut titles = std::collections::BTreeMap::new();
        let mut idents = Vec::new();
        let mut left_out = Vec::new();
        for e in entries.iter().filter(|e| e.enabled && e.ident != super::plugin_loader::LOADER_IDENT) {
            let rev = installed.get(&e.ident).and_then(|revs| Self::effective_rev(e, revs));
            let title = rev.as_ref().and_then(|r| self.manifest_of(&e.ident, r)).map_or_else(|| e.ident.clone(), |m| m.title);
            let own_file = rev.as_ref().is_some_and(|r| sources.iter().any(|m| m.ident == e.ident && &m.rev == r && m.source == Source::Local) && self.review_state(&e.ident, r) == "unreviewed");
            if own_file {
                left_out.push(LeftOut { title, why: "installed from a file that is not a published release".into() });
            } else if idents.len() == SHARE_MAX {
                left_out.push(LeftOut { title, why: OVER_WHY.into() });
            } else {
                idents.push(e.ident.clone());
                titles.insert(e.ident.clone(), title);
            }
        }
        if idents.is_empty() {
            let why = left_out.iter().map(|m| format!("{}: {}", m.title, m.why)).collect::<Vec<_>>().join("; ");
            return Err(invalid(if why.is_empty() { "Nothing to share: this loadout has no mod switched on.".into() } else { format!("Nothing to share. {why}.") }));
        }
        let body = json!({ "title": l.name, "idents": idents, "unlisted": true });
        let text = self.gateway(ApiRequest::json("POST", String::new(), &body).with_token(Some(token)), "bundles")?;
        let answer: Value = serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))?;
        let list = |key: &str| answer[key].as_array().into_iter().flatten().filter_map(Value::as_str).map(|i| titles.get(i).cloned().unwrap_or_else(|| i.to_owned())).collect::<Vec<_>>();
        let code = super::deeplink::share_code(answer["code"].as_str().unwrap_or_default()).map_err(|_| invalid("The server sent something unexpected."))?;
        left_out.extend(list("skipped").into_iter().map(|title| LeftOut { title, why: "not published on HorizonMods".into() }));
        left_out.extend(list("over").into_iter().map(|title| LeftOut { title, why: OVER_WHY.into() }));
        Ok(SharedLoadout { link: format!("horizon://bundle/{code}"), shared: list("idents"), left_out, code })
    }

    /// Takes back a code made by sharing: it stops opening for everyone.
    pub fn loadouts_unshare(&self, code: &str) -> Res<()> {
        let code = super::deeplink::share_code(code)?;
        let token = self.signed_in()?;
        self.gateway(ApiRequest::json("DELETE", String::new(), &json!({})).with_token(Some(token)), &format!("bundles/{code}"))?;
        Ok(())
    }

    /// The codes this account shared and has not taken back, newest first.
    pub fn loadouts_shared(&self) -> Res<Vec<SharedCode>> {
        let token = self.signed_in()?;
        let text = self.gateway(ApiRequest::get(String::new()).with_token(Some(token)), "me/bundles")?;
        let answer: Value = serde_json::from_str(&text).map_err(|_| invalid("The server sent something unexpected."))?;
        let items = answer["items"].as_array().ok_or_else(|| invalid("The server sent something unexpected."))?;
        Ok(items
            .iter()
            .filter(|b| b["unlisted"] == true)
            .filter_map(|b| {
                Some(SharedCode {
                    code: super::deeplink::share_code(b["code"].as_str()?).ok()?,
                    title: b["title"].as_str()?.to_owned(),
                    mods: b["mods"].as_array().into_iter().flatten().filter_map(|m| m["title"].as_str().map(str::to_owned)).collect(),
                })
            })
            .collect())
    }

    /// A new loadout with these mods switched on, to keep what a friend shared. It is not switched to. Mods that are not installed
    /// are listed with it as missing, like in an imported one.
    pub fn loadouts_from(&self, name: &str, idents: &[String]) -> Res<Loadout> {
        let part = |s: &str| !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
        if idents.is_empty() || idents.len() > SHARE_MAX || !idents.iter().all(|i| i.split_once('/').is_some_and(|(o, s)| part(o) && part(s))) {
            return Err(invalid("These are not mods a loadout can hold."));
        }
        let base = Some(name.trim()).filter(|n| !n.is_empty()).unwrap_or("Shared loadout");
        let gid = self.game_row_id()?;
        for n in 1..20 {
            let name = if n == 1 { fit_name(base, "") } else { fit_name(base, &format!(" ({n})")) };
            let made = self.vault().create_loadout(gid, &name);
            match made {
                Ok(l) => {
                    let mut entries: Vec<Entry> = Vec::new();
                    for i in idents {
                        if !entries.iter().any(|e| &e.ident == i) {
                            entries.push(Entry { ident: i.clone(), enabled: true, pinned_rev: None, tunables: json!({}) });
                        }
                    }
                    self.vault().set_entries(l.id, &entries)?;
                    self.touch_loadout(l.id)?;
                    self.hold_adult_mods();
                    return self.loadout_dto(&l, self.active_loadout()?.id);
                }
                Err(VaultError::Conflict(_)) => {}
                Err(e) => return Err(e.into()),
            }
        }
        Err(invalid("A loadout with that name already exists."))
    }

    pub fn loadouts_export(&self, id: &str, path: &str) -> Res<()> {
        let l = self.loadout_by_id(id)?;
        let out = new_file(path, "hzloadout")?;
        let json = self.vault().export_loadout(l.id)?;
        write_atomic(&out, json.as_bytes())
    }

    pub fn loadouts_import(&self, path: &str) -> Res<Loadout> {
        let file = existing_file(path, "hzloadout")?;
        if std::fs::metadata(&file)?.len() > MAX_LOADOUT_FILE {
            return Err(invalid("That loadout file is too large."));
        }
        let text = text_of(&std::fs::read(&file)?).ok_or_else(|| invalid("That loadout file is not readable text."))?;
        // some editors put a mark before the text
        let text = text.trim_start_matches('\u{feff}');
        let mut doc: Value = serde_json::from_str(text).ok().filter(|d: &Value| d["format"] == hz_vault::LOADOUT_FORMAT).ok_or_else(|| invalid("That is not a loadout file."))?;
        if doc["version"].as_u64().is_some_and(|v| v > u64::from(hz_vault::LOADOUT_VERSION)) {
            return Err(invalid("That loadout file was made by a newer HorizonMods. Update this one first."));
        }
        // The same name rules as creating one: trimmed, not empty, at most NAME_MAX characters.
        let base = doc.get("name").and_then(Value::as_str).map(plain_name).filter(|n| !n.is_empty()).unwrap_or_else(|| "Imported loadout".to_owned());
        let gid = self.game_row_id()?;
        // The file's own name wins unless it is taken; then number it instead of failing.
        for n in 1..20 {
            doc["name"] = Value::from(if n == 1 { fit_name(&base, "") } else { fit_name(&base, &format!(" ({n})")) });
            let imported = self.vault().import_loadout(gid, &doc.to_string());
            match imported {
                Ok(l) => {
                    let dropped = self.drop_revoked_pins(l.id)?;
                    let options = self.drop_unchecked_options(l.id)?;
                    self.touch_loadout(l.id)?;
                    // a shared file may switch on 18+ mods: off for the person here unless they are 18 or older
                    self.hold_adult_mods();
                    let mut dto = self.loadout_dto(&l, self.active_loadout()?.id)?;
                    dto.dropped_pins = dropped;
                    dto.dropped_options = options;
                    return Ok(dto);
                }
                Err(VaultError::Conflict(_)) => {}
                Err(VaultError::Invalid(_) | VaultError::Json(_)) => return Err(invalid("That loadout file is damaged, so nothing was imported.")),
                Err(e) => return Err(e.into()),
            }
        }
        Err(invalid("A loadout with that name already exists."))
    }
}

#[cfg(test)]
mod name_tests {
    use super::*;

    #[test]
    fn names_fit_in_sixty_characters_whatever_the_suffix() {
        let long = "x".repeat(500);
        assert_eq!(fit_name(&long, "").chars().count(), NAME_MAX);
        assert_eq!(fit_name(&long, " (2)").chars().count(), NAME_MAX);
        assert!(fit_name(&long, " (2)").ends_with("x (2)"));
        assert_eq!(fit_name("  Weekend  ", " copy"), "Weekend copy");
        assert_eq!(fit_name("ñ".repeat(70).as_str(), "").chars().count(), NAME_MAX, "counts characters, not bytes");
    }
}
