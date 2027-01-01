//! The Sequence: load order of the active loadout, auto-sorting and the plain-language clash list.
use super::dto::{Clash, SequenceState};
use super::{Backend, Res};
use crate::error::invalid;
use hz_apply::{PlanMod, StagedPack};
use hz_kernel::graph::{GraphError, SeqItem, sequence};
use hz_kernel::{AppError, ErrorCode};
use hz_vault::Entry;
use std::collections::{BTreeMap, BTreeSet};

/// New order for `auto_sort`: dependencies first, everything else where it was; locked entries keep their slot.
pub(crate) fn auto_order(current: &[SeqItem], locked: &BTreeSet<String>) -> Result<Vec<String>, GraphError> {
    let sorted = sequence(current)?;
    let mut free = sorted.into_iter().filter(|i| !locked.contains(i));
    Ok(current.iter().map(|c| if locked.contains(&c.ident) { Some(c.ident.clone()) } else { free.next() }).map(|o| o.unwrap_or_default()).collect())
}

fn cycle_error(path: &[String]) -> AppError {
    AppError::new(ErrorCode::Cycle, path.join(" -> "))
}

/// Whether a version lies in the range a mod gives. A test version (`2.1.0-beta.1`) counts as the version it leads to, so a creator
/// can try one with the mods that need it. A range that cannot be read refuses nothing.
pub(super) fn accepts(range: &str, rev: &str) -> bool {
    let (Ok(range), Ok(rev)) = (hz_kernel::graph::parse_range(range), semver::Version::parse(rev)) else { return true };
    range.matches(&rev) || range.matches(&semver::Version::new(rev.major, rev.minor, rev.patch))
}

impl Backend {
    pub(super) fn locked_key(lo: i64) -> String {
        format!("sequence.locked.{lo}")
    }

    /// Mods that are switched on, in Sequence order, ready to plan.
    pub(crate) fn enabled_plan_mods(&self) -> Res<Vec<PlanMod>> {
        let (_, entries) = self.active_entries()?;
        let installed = self.installed_revs()?;
        let mut out = Vec::new();
        for e in entries.iter().filter(|e| e.enabled) {
            let rev = installed.get(&e.ident).and_then(|r| Self::effective_rev(e, r)).ok_or_else(|| invalid(format!("{} is not installed.", e.ident)))?;
            let staged = StagedPack::open(&self.staged_dir(&e.ident, &rev)).map_err(|_| invalid(format!("The files of {} {rev} are missing or damaged. Open the Garage and press Repair on it.", e.ident)))?;
            out.push(staged.to_plan_mod());
        }
        Ok(out)
    }

    /// The switched-on mods that need `ident`, and the versions of it each of them accepts.
    pub(crate) fn needed_by(&self, ident: &str) -> Res<Vec<(String, String)>> {
        let installed = self.installed_revs()?;
        let on = self.active_entries()?.1.into_iter().filter(|e| e.enabled);
        let needs = on.filter_map(|e| Some((self.manifest_of(&e.ident, &Self::effective_rev(&e, installed.get(&e.ident)?)?)?.needs, e.ident)));
        Ok(needs.flat_map(|(needs, by)| needs.into_iter().filter(|n| n.ident == ident).map(move |n| (by.clone(), n.range))).collect())
    }

    /// Planning only orders the mods it is given, so a needed one that is not among them is noticed here.
    pub(crate) fn refuse_missing_needs(&self, mods: &[PlanMod]) -> Res<()> {
        let on: BTreeSet<&str> = mods.iter().map(|m| m.ident.as_str()).collect();
        for m in mods {
            let missing: Vec<&str> = m.needs.iter().map(String::as_str).filter(|n| !on.contains(n)).collect();
            if let Some((need, why)) = missing.iter().find_map(|n| Some((n, self.stays_off(n)?))) {
                return Err(invalid(format!("{} needs {need}. {why} Otherwise switch {} off.", m.ident, m.ident)));
            }
            if !missing.is_empty() {
                return Err(invalid(format!("{} needs {}, which is not switched on. Switch it on in the Garage (install it first if it is not there), or switch {} off.", m.ident, missing.join(", "), m.ident)));
            }
        }
        Ok(())
    }

    /// Why a mod can't be switched on just now, if it can't: revoked, or for adults only.
    fn stays_off(&self, ident: &str) -> Option<String> {
        let revoked = self.library_list().ok()?.into_iter().find(|m| m.ident == ident).and_then(|m| Some(format!("{ident} {} {} and stays off. Look for another version of it.", m.rev, super::revoked::revoked_text(&m.revoked?))));
        revoked.or_else(|| self.refuse_adult_mod(ident).err().map(|e| e.message))
    }

    /// The needed mods that are on, but in a version the mod does not accept: (mod, needed one, its version, what is accepted).
    pub(crate) fn wrong_versions(&self, on: &[(String, String)]) -> Vec<(String, String, String, String)> {
        let mut out = Vec::new();
        for (ident, rev) in on {
            for n in self.manifest_of(ident, rev).map(|m| m.needs).unwrap_or_default() {
                if let Some((_, have)) = on.iter().find(|(i, _)| *i == n.ident)
                    && !accepts(&n.range, have)
                {
                    out.push((ident.clone(), n.ident, have.clone(), n.range));
                }
            }
        }
        out
    }

    pub(crate) fn refuse_wrong_versions(&self, mods: &[PlanMod]) -> Res<()> {
        let on: Vec<_> = mods.iter().map(|m| (m.ident.clone(), m.rev.clone())).collect();
        match self.wrong_versions(&on).into_iter().next() {
            Some((ident, need, have, range)) => Err(invalid(format!("{ident} needs {need} in version {range}, and {have} is the one in use. Update it, choose another version of it in the Garage, or switch {ident} off."))),
            None => Ok(()),
        }
    }

    fn seq_items(&self, entries: &[Entry]) -> Res<Vec<SeqItem>> {
        let installed = self.installed_revs()?;
        Ok(entries
            .iter()
            .map(|e| {
                let after = installed
                    .get(&e.ident)
                    .and_then(|r| Self::effective_rev(e, r))
                    .and_then(|rev| StagedPack::open(&self.staged_dir(&e.ident, &rev)).ok())
                    .map(|s| s.manifest.needs)
                    .unwrap_or_default();
                SeqItem { ident: e.ident.clone(), after }
            })
            .collect())
    }

    pub fn sequence_get(&self) -> Res<SequenceState> {
        let (lo, entries) = self.active_entries()?;
        let order: Vec<String> = entries.iter().map(|e| e.ident.clone()).collect();
        let locked = self.kv_json::<Vec<String>>(&Self::locked_key(lo.id)).unwrap_or_default().into_iter().filter(|l| order.contains(l)).collect();
        Ok(SequenceState { clashes: self.clashes(&entries), order, locked })
    }

    pub fn sequence_set(&self, order: &[String], locked: &[String]) -> Res<SequenceState> {
        let (lo, entries) = self.active_entries()?;
        let have: BTreeSet<&str> = entries.iter().map(|e| e.ident.as_str()).collect();
        let want: BTreeSet<&str> = order.iter().map(String::as_str).collect();
        if want.len() != order.len() || have != want {
            return Err(invalid("The order must list every installed mod exactly once."));
        }
        if !locked.iter().all(|l| want.contains(l.as_str())) {
            return Err(invalid("A locked mod is not in the order."));
        }
        let mut by: BTreeMap<String, Entry> = entries.into_iter().map(|e| (e.ident.clone(), e)).collect();
        let reordered: Vec<Entry> = order.iter().filter_map(|i| by.remove(i)).collect();
        self.vault().set_entries(lo.id, &reordered)?;
        self.set_kv_json(&Self::locked_key(lo.id), &locked)?;
        self.touch_loadout(lo.id)?;
        self.sequence_get()
    }

    pub fn sequence_auto_sort(&self) -> Res<SequenceState> {
        let (lo, entries) = self.active_entries()?;
        let mut items = self.seq_items(&entries)?;
        if sequence(&items).is_err() {
            // mods that are off may need each other in a loop; that must not keep the others from being sorted
            for (item, _) in items.iter_mut().zip(&entries).filter(|(_, e)| !e.enabled) {
                item.after.clear();
            }
        }
        let locked: BTreeSet<String> = self.kv_json::<Vec<String>>(&Self::locked_key(lo.id)).unwrap_or_default().into_iter().collect();
        let order = auto_order(&items, &locked).map_err(|e| match e {
            GraphError::Cycle { path } => cycle_error(&path),
            other => invalid(other.to_string()),
        })?;
        self.sequence_set(&order, &locked.into_iter().collect::<Vec<_>>())
    }

    /// Cycles, declared incompatibilities and files that several mods write.
    pub(crate) fn clashes(&self, entries: &[Entry]) -> Vec<Clash> {
        let mut out = Vec::new();
        let enabled: Vec<&Entry> = entries.iter().filter(|e| e.enabled).collect();
        let on: BTreeSet<&str> = enabled.iter().map(|e| e.ident.as_str()).collect();

        let on_entries: Vec<Entry> = enabled.iter().map(|e| (*e).clone()).collect();
        if let Ok(items) = self.seq_items(&on_entries)
            && let Err(GraphError::Cycle { path }) = sequence(&items)
        {
            out.push(Clash { kind: "cycle", explanation: format!("These mods need each other in a loop: {}.", path.join(" -> ")), idents: path, files: vec![], winner: None });
        }

        let installed = self.installed_revs().unwrap_or_default();
        // the messages name mods the way the rest of the app does, not by their ids
        let title = |ident: &str| {
            let e = entries.iter().find(|e| e.ident == ident)?;
            let rev = Self::effective_rev(e, installed.get(ident)?)?;
            self.manifest_of(ident, &rev).map(|m| m.title)
        };
        let title = |ident: &str| title(ident).unwrap_or_else(|| ident.to_owned());
        let mut seen = BTreeSet::new();
        for e in &enabled {
            let manifest = installed.get(&e.ident).and_then(|r| Self::effective_rev(e, r)).and_then(|rev| self.manifest_of(&e.ident, &rev));
            for other in manifest.iter().flat_map(|m| &m.clashes).filter(|c| on.contains(c.as_str())) {
                let pair = if e.ident < *other { (e.ident.clone(), other.clone()) } else { (other.clone(), e.ident.clone()) };
                if seen.insert(pair) {
                    out.push(Clash {
                        kind: "declared",
                        explanation: format!("{} says it does not work together with {}. Turn one of them off.", title(&e.ident), title(other)),
                        idents: vec![e.ident.clone(), other.clone()],
                        files: vec![],
                        winner: None,
                    });
                }
            }
        }

        // A mod set that cannot be planned is reported by Preview/Launch; here it only means no file clashes to show.
        if let Ok(plan) = self.enabled_plan_mods().and_then(|m| Ok(hz_apply::plan(&m)?)) {
            let mut grouped: BTreeMap<(String, Vec<String>), Vec<String>> = BTreeMap::new();
            for c in &plan.conflicts {
                grouped.entry((c.winner.clone(), c.losers.clone())).or_default().push(c.dest.as_str().to_owned());
            }
            for ((winner, losers), files) in grouped {
                let mut idents = losers.clone();
                idents.push(winner.clone());
                out.push(Clash {
                    kind: "file",
                    explanation: {
                        let (won, lost) = (title(&winner), losers.iter().map(|l| title(l)).collect::<Vec<_>>().join(", "));
                        let what = if files.len() == 1 { files[0].clone() } else { format!("{} files, for example {}", files.len(), files[0]) };
                        format!("{won} and {lost} both write {what}. {won} loads later, so it wins.")
                    },
                    idents,
                    files,
                    winner: Some(winner),
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(i: &str, after: &[&str]) -> SeqItem {
        SeqItem { ident: i.into(), after: after.iter().map(|s| (*s).into()).collect() }
    }

    #[test]
    fn dependencies_move_before_dependents_and_locked_stay() {
        let items = [item("a", &["c"]), item("b", &[]), item("c", &[])];
        assert_eq!(auto_order(&items, &BTreeSet::new()).unwrap(), ["b", "c", "a"]);
        let locked = BTreeSet::from(["b".to_owned()]);
        assert_eq!(auto_order(&items, &locked).unwrap(), ["c", "b", "a"]);
    }

    #[test]
    fn cycles_are_reported() {
        let items = [item("a", &["b"]), item("b", &["a"])];
        assert!(matches!(auto_order(&items, &BTreeSet::new()), Err(GraphError::Cycle { .. })));
    }
}
