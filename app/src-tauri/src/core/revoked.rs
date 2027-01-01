//! What a new signed index means for the mods on this PC, in words: why a release was revoked, that its creator withdrew
//! it, that a mod is now for adults only. The UI is told whenever any of it may have changed.
use super::dto::Account;
use super::{Backend, Res};
use crate::error::invalid;
use hz_index::IndexState;
use std::collections::BTreeSet;

/// "1" once the server said the signed-in player is under 18.
const MINOR: &str = "account.minor";
/// "1" once the server said the signed-in player is 18 or older, "0" when it did not (or not yet, for a new sign-in).
const ADULT: &str = "account.adult";
/// The 18+ mods switched off because nobody 18 or older was signed in: (loadout, ident).
const HELD: &str = "adult.held";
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

/// The mods among these that cannot be switched on, with who took them back. Empty when there are none.
pub(crate) fn stay_off_text(mods: &[super::dto::LibraryMod]) -> String {
    let (creator, staff): (Vec<_>, Vec<_>) = mods.iter().filter(|m| m.revoked.is_some()).partition(|m| m.revoked.as_deref() == Some("withdrawn"));
    let say = |who: &str, mods: Vec<&super::dto::LibraryMod>| {
        let stay = if mods.len() == 1 { "it stays" } else { "they stay" };
        (!mods.is_empty()).then(|| format!("{who} {}, so {stay} off.", listed(&mods.iter().map(|m| m.ident.clone()).collect::<Vec<_>>())))
    };
    [say("HorizonMods moderators revoked", staff), say("The creator withdrew", creator)].into_iter().flatten().collect::<Vec<_>>().join(" ")
}

/// Why 18+ mods are off for the person at this PC.
enum Block {
    Guest,
    Minor,
    /// Signed in, but the server has no date of birth, or has not answered yet.
    Unknown,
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
        let _ = self.set_kv(ADULT, if adult { "1" } else { "0" });
        self.hold_adult_mods();
    }

    /// Nobody is signed in any more, or somebody else is: what the server said about the last person counts for nobody.
    pub(crate) fn forget_age(&self) {
        let _ = self.set_kv(MINOR, "");
        let _ = self.set_kv(ADULT, "0");
        self.hold_adult_mods();
    }

    /// Why the person at this PC can't use 18+ mods, or None: a signed-in player the server knows to be 18 or older can.
    /// The server's answer is kept, so an adult who is offline keeps their mods. `ADULT` is empty only after an update
    /// from a version that did not ask yet: then nothing changes until the server answers.
    fn adult_block(&self) -> Option<Block> {
        if matches!(self.account_get(), Account::Guest) {
            return Some(Block::Guest);
        }
        match (self.kv(MINOR).as_deref(), self.kv(ADULT).as_deref()) {
            (Some("1"), _) => Some(Block::Minor),
            (_, Some("0")) => Some(Block::Unknown),
            _ => None,
        }
    }

    /// A signed-in player who is not known to be under 18 or without a date of birth: 18+ mods are not held for them.
    pub(crate) fn may_use_adult_mods(&self) -> bool {
        self.adult_block().is_none()
    }

    fn for_adults_only(&self, ident: &str) -> bool {
        self.index_cached().is_some_and(|c| c.index.find_mod(ident).is_some_and(|m| m.adult))
    }

    /// Refuses to switch on a mod marked 18+ for anyone but a signed-in player who is 18 or older.
    pub(crate) fn refuse_adult_mod(&self, ident: &str) -> Res<()> {
        let Some(why) = self.adult_block().filter(|_| self.for_adults_only(ident)) else { return Ok(()) };
        Err(invalid(match why {
            Block::Minor => format!("{ident} is for people aged 18 and over, so it stays off."),
            Block::Guest => format!("{ident} is for people aged 18 and over. Sign in to switch it on."),
            Block::Unknown => format!("{ident} is for people aged 18 and over. To use it, turn on \"Show adult content in Discover\" in Settings: it asks for your date of birth once."),
        }))
    }

    /// Keeps 18+ mods off, in every loadout and out of the game folder, while nobody known to be 18 or older is signed in,
    /// and switches the ones it switched off on again for the next adult. Runs when any of that may have changed, and
    /// before every launch.
    pub(crate) fn hold_adult_mods(&self) {
        let block = self.adult_block();
        let (off, on) = self.sync_adult_mods(block.is_some()).unwrap_or_default();
        if let Some(why) = block {
            // a failure (the game runs, or its drive is unplugged) is tried again before the next launch
            let _ = self.take_out(&|ident, _| self.for_adults_only(ident));
            if !off.is_empty() {
                let (are, them) = if off.len() == 1 { ("it is", "it") } else { ("they are", "them") };
                let why = match why {
                    Block::Minor => format!("Switched off because {are} for people aged 18 and over"),
                    Block::Guest => format!("Switched off because {are} for people aged 18 and over and nobody is signed in. Sign in to get {them} back"),
                    Block::Unknown => format!("Switched off because {are} for people aged 18 and over. To get {them} back, turn on \"Show adult content in Discover\" in Settings, which asks for your date of birth once"),
                };
                self.notice("adult", &format!("{why}: {}.", listed(&off)));
            }
        }
        if !on.is_empty() {
            self.notice("adult", &format!("Switched on again: {}.", listed(&on)));
        }
        if !off.is_empty() || !on.is_empty() {
            self.emit("library", &serde_json::Value::Null);
        }
    }

    /// A copy of a loadout made while 18+ mods are held is held too, so the next adult gets them back in both.
    pub(crate) fn hold_in_copy(&self, from: i64, to: i64) -> Res<()> {
        let mut held: BTreeSet<(i64, String)> = self.kv_json(HELD).unwrap_or_default();
        let copied: Vec<(i64, String)> = held.iter().filter(|(l, _)| *l == from).map(|(_, i)| (to, i.clone())).collect();
        if copied.is_empty() {
            return Ok(());
        }
        held.extend(copied);
        self.set_kv_json(HELD, &held)
    }

    /// The database gives the number of a deleted loadout out again, so nothing may stay under it.
    pub(crate) fn forget_held(&self, loadout: i64) -> Res<()> {
        let mut held: BTreeSet<(i64, String)> = self.kv_json(HELD).unwrap_or_default();
        held.retain(|(l, _)| *l != loadout);
        self.set_kv_json(HELD, &held)
    }

    /// The mods this switched off and on. What it switched off is remembered by loadout, so a mod the player had off
    /// already stays off for them.
    fn sync_adult_mods(&self, blocked: bool) -> Res<(Vec<String>, Vec<String>)> {
        if blocked && self.index_cached().is_none() {
            return Ok((vec![], vec![])); // nothing says which mods are 18+ now: what is off for that stays off
        }
        let held: BTreeSet<(i64, String)> = self.kv_json(HELD).unwrap_or_default();
        let installed = self.installed_revs()?;
        let clashes: Vec<(String, Vec<String>)> = if held.is_empty() { vec![] } else { self.library_list().unwrap_or_default().into_iter().map(|m| (m.ident, m.clashes)).collect() };
        let clash = |a: &str, b: &str| clashes.iter().any(|(i, c)| (i == a && c.iter().any(|x| x == b)) || (i == b && c.iter().any(|x| x == a)));
        let (mut off, mut on, mut keep) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        let loadouts: Vec<i64> = {
            let v = self.vault();
            let mut ids = Vec::new();
            for g in v.games()? {
                ids.extend(v.loadouts(g.id)?.into_iter().map(|l| l.id));
            }
            ids
        };
        for id in loadouts {
            let mut entries = self.vault().entries(id)?;
            let mut changed = false;
            for i in 0..entries.len() {
                let ident = entries[i].ident.clone();
                let hold = blocked && self.for_adults_only(&ident);
                let was = held.contains(&(id, ident.clone()));
                if hold && (entries[i].enabled || was) {
                    keep.insert((id, ident.clone()));
                }
                if hold && entries[i].enabled {
                    entries[i].enabled = false;
                    changed = true;
                    off.insert(ident);
                } else if !hold && was && !entries[i].enabled {
                    // revoked in the meantime, or something it does not work with is on now: it stays off
                    let revoked = installed.get(&ident).and_then(|r| Self::effective_rev(&entries[i], r)).is_none_or(|rev| self.revocation_reason(&ident, &rev).is_some());
                    if !revoked && !entries.iter().any(|o| o.enabled && clash(&o.ident, &ident)) {
                        entries[i].enabled = true;
                        changed = true;
                        on.insert(ident);
                    }
                }
            }
            if changed {
                self.vault().set_entries(id, &entries)?;
                self.touch_loadout(id)?;
            }
        }
        if keep != held {
            self.set_kv_json(HELD, &keep)?;
        }
        Ok((off.into_iter().collect(), on.into_iter().collect()))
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
