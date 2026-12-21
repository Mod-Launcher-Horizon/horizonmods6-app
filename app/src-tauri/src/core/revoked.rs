//! What a new signed index means for the mods on this PC, in words: why a release was revoked, that its creator withdrew
//! it, that a mod is now for adults only. The UI is told whenever any of it may have changed.
use super::{Backend, Res};
use crate::error::invalid;
use hz_index::IndexState;
use std::collections::BTreeSet;

/// "1" once the server said the last signed-in player is under 18. It stays after signing out: only another account's
/// answer changes it.
const MINOR: &str = "account.minor";
/// The index the UI was last told about: its seq, and whether it had expired.
const TOLD_INDEX: &str = "index.told";
/// Withdrawn releases the player was told about (ident@rev, comma-separated).
const WITHDRAWN_TOLD: &str = "index.withdrawn_told";

/// Why a release was revoked: the server sends a code, players get words.
pub(crate) fn revoked_text(code: &str) -> String {
    let why = match code {
        "withdrawn" => return "was withdrawn by its creator".into(),
        "malware" => "malware",
        "stolen" => "it uses someone else's work without permission",
        "licence" => "a licence problem",
        "broken" => "it breaks the game or other mods",
        "" | "other" => return "was revoked by HorizonMods moderators".into(),
        text => text,
    };
    format!("was revoked by HorizonMods moderators ({why})")
}

fn listed(names: &[String]) -> String {
    names.join(", ")
}

impl Backend {
    /// After a refresh. The Garage shows what the index says about each mod, so it reads the library again when that may
    /// have changed.
    pub(crate) fn tell_library_changed(&self) {
        self.tell_withdrawn();
        self.hold_adult_mods();
        let now = self.index_cached().map(|c| format!("{} {}", c.index.seq, c.state == IndexState::Expired)).unwrap_or_default();
        if self.kv(TOLD_INDEX).unwrap_or_default() != now {
            let _ = self.set_kv(TOLD_INDEX, &now);
            self.emit("library", &serde_json::Value::Null);
        }
    }

    /// The message for mods a new index switched off. A creator's own withdrawal is not put on the moderators.
    pub(crate) fn switched_off_text(&self, off: &[String]) -> String {
        let installed = self.installed_revs().unwrap_or_default();
        let theirs = |i: &String| installed.get(i).into_iter().flatten().any(|r| self.revocation_reason(i, r).as_deref() == Some("withdrawn"));
        let (creator, staff): (Vec<String>, Vec<String>) = off.iter().cloned().partition(theirs);
        let mut out = Vec::new();
        if !staff.is_empty() {
            out.push(format!("Switched off because HorizonMods moderators revoked {}: {}.", if staff.len() == 1 { "it" } else { "them" }, listed(&staff)));
        }
        if !creator.is_empty() {
            out.push(format!("Switched off because {} creator withdrew {}: {}.", if creator.len() == 1 { "its" } else { "their" }, if creator.len() == 1 { "it" } else { "them" }, listed(&creator)));
        }
        out.join(" ")
    }

    /// Installed versions that must not be used any more.
    pub(crate) fn revoked_revs(&self, ident: &str, revs: &[String]) -> Vec<String> {
        let Some(c) = self.index_cached() else { return Vec::new() };
        revs.iter().filter(|r| c.index.is_revoked(ident, r)).cloned().collect()
    }

    /// Says once that a release someone has is no longer offered. It keeps working.
    fn tell_withdrawn(&self) {
        let (Some(c), Ok(installed)) = (self.index_cached(), self.installed_revs()) else { return };
        let known = self.kv(WITHDRAWN_TOLD).unwrap_or_default();
        let known: BTreeSet<&str> = known.split(',').filter(|s| !s.is_empty()).collect();
        let now: BTreeSet<String> = installed
            .iter()
            .flat_map(|(ident, revs)| revs.iter().map(move |r| (ident, r)))
            .filter(|(i, r)| c.index.find(i, r).is_some_and(|x| x.withdrawn) && !c.index.is_revoked(i, r))
            .map(|(i, r)| format!("{i}@{r}"))
            .collect();
        let fresh: Vec<String> = now.iter().filter(|x| !known.contains(x.as_str())).map(|x| x.replace('@', " ")).collect();
        if !fresh.is_empty() {
            let (is, it) = if fresh.len() == 1 { ("is", "It keeps") } else { ("are", "They keep") };
            self.notice("withdrawn", &format!("{} {is} no longer offered: withdrawn by the creator or taken down. {it} working here, but may not get fixes.", listed(&fresh)));
        }
        let _ = self.set_kv(WITHDRAWN_TOLD, &now.into_iter().collect::<Vec<_>>().join(","));
    }

    // ---- 18+ mods

    /// The server's answer about the signed-in account's age.
    pub(crate) fn note_age(&self, birth_set: bool, adult: bool) {
        let _ = self.set_kv(MINOR, if birth_set && !adult { "1" } else { "" });
        self.hold_adult_mods();
    }

    fn for_adults_only(&self, ident: &str) -> bool {
        self.index_cached().is_some_and(|c| c.index.find_mod(ident).is_some_and(|m| m.adult))
    }

    /// Refuses a mod marked 18+ for a player the server knows to be under 18.
    pub(crate) fn refuse_adult_mod(&self, ident: &str) -> Res<()> {
        if self.kv(MINOR).as_deref() == Some("1") && self.for_adults_only(ident) {
            return Err(invalid(format!("{ident} is for people aged 18 and over, so it stays off.")));
        }
        Ok(())
    }

    /// Switches off, in every loadout, the mods that are marked 18+ now, for a player who is under 18.
    fn hold_adult_mods(&self) {
        if self.kv(MINOR).as_deref() != Some("1") {
            return;
        }
        let off = (|| -> Res<BTreeSet<String>> {
            let mut off = BTreeSet::new();
            let games = self.vault().games()?;
            for g in games {
                let loadouts = self.vault().loadouts(g.id)?;
                for l in loadouts {
                    let mut entries = self.vault().entries(l.id)?;
                    let mut changed = false;
                    for e in entries.iter_mut().filter(|e| e.enabled && self.for_adults_only(&e.ident)) {
                        e.enabled = false;
                        changed = true;
                        off.insert(e.ident.clone());
                    }
                    if changed {
                        self.vault().set_entries(l.id, &entries)?;
                        self.touch_loadout(l.id)?;
                    }
                }
            }
            Ok(off)
        })()
        .unwrap_or_default();
        if !off.is_empty() {
            self.notice("adult", &format!("Switched off because {} now for people aged 18 and over: {}.", if off.len() == 1 { "it is" } else { "they are" }, listed(&off.into_iter().collect::<Vec<_>>())));
            self.emit("library", &serde_json::Value::Null);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasons_are_words_not_codes() {
        assert_eq!(revoked_text("withdrawn"), "was withdrawn by its creator");
        assert_eq!(revoked_text("other"), "was revoked by HorizonMods moderators");
        assert!(revoked_text("broken").ends_with("(it breaks the game or other mods)"));
        assert!(revoked_text("something new").ends_with("(something new)"));
    }
}
