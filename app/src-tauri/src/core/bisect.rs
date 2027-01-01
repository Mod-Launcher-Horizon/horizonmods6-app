//! Safe Launch: find the mod that crashes the game by switching mods on in halves across launches.
//!
//! `order` is the planned Sequence, so a mod's dependencies always sit before it. Trials are
//! always a prefix of the suspects, which keeps every trial closed under dependencies.
//!
//! The first launch is made without any mod: when the game crashes then too, no mod is to blame. A single suspect left over
//! is launched once more with nothing but what it needs before it is named, because it may only crash next to another mod.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Step {
    NoMods,
    Halves,
    Alone,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bisect {
    all: Vec<String>,
    /// The version of each mod when the session began.
    revs: BTreeMap<String, String>,
    needs: BTreeMap<String, Vec<String>>,
    cleared: Vec<String>,
    suspects: Vec<String>,
    trial: Vec<String>,
    step: Step,
    round: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// It ran without mods, so a mod may be the cause: the groups come next.
    ModsNext { suspects: usize },
    /// Keep going: this many mods are still under suspicion.
    Narrowed { suspects: usize },
    /// One mod is left; the next launch tries it without the others.
    ConfirmNext(String),
    Found(String),
    /// The game crashes without any mod too.
    NotAMod,
    /// It crashes the game together with other mods, but not by itself.
    OnlyTogether(String),
    /// Every group ran fine, so no single mod explains the crash.
    Inconclusive,
}

impl Bisect {
    pub fn new(order: Vec<String>, needs: BTreeMap<String, Vec<String>>) -> Self {
        Self { suspects: order.clone(), all: order, revs: BTreeMap::new(), needs, cleared: Vec::new(), trial: Vec::new(), step: Step::NoMods, round: 0 }
    }

    pub fn with_revs(self, revs: BTreeMap<String, String>) -> Self {
        Self { revs, ..self }
    }

    /// A session only continues while the enabled mods and their versions are the same as when it began: what ran fine in one
    /// version says nothing about the next.
    pub fn is_for(&self, order: &[String], revs: &BTreeMap<String, String>) -> bool {
        self.all == order && self.revs == *revs
    }

    pub fn round(&self) -> u32 {
        self.round
    }

    pub fn trial_len(&self) -> usize {
        self.trial.len()
    }

    /// The mods to switch on for the next launch, in Sequence order: everything cleared so far plus the next group.
    pub fn start_trial(&mut self) -> Vec<String> {
        self.round += 1;
        let n = self.suspects.len();
        self.trial = match self.step {
            Step::NoMods => Vec::new(),
            Step::Halves | Step::Alone => self.suspects[..if n <= 1 { n } else { n.div_ceil(2) }].to_vec(),
        };
        let on: BTreeSet<String> = match self.step {
            Step::NoMods => BTreeSet::new(),
            Step::Halves => self.cleared.iter().chain(&self.trial).cloned().collect(),
            Step::Alone => self.with_needs(&self.trial),
        };
        self.all.iter().filter(|i| on.contains(*i)).cloned().collect()
    }

    /// The last launch says nothing about the mods (the game never started): the same group is tried again.
    pub fn undo_trial(&mut self) {
        self.round = self.round.saturating_sub(1);
        self.trial.clear();
    }

    /// These mods and everything they need, directly or not.
    fn with_needs(&self, of: &[String]) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let mut todo = of.to_vec();
        while let Some(i) = todo.pop() {
            if out.insert(i.clone()) {
                todo.extend(self.needs.get(&i).into_iter().flatten().cloned());
            }
        }
        out
    }

    pub fn report(&mut self, crashed: bool) -> Outcome {
        match self.step {
            Step::NoMods if crashed => return Outcome::NotAMod,
            Step::NoMods => {
                self.step = Step::Halves;
                return Outcome::ModsNext { suspects: self.suspects.len() };
            }
            Step::Alone => {
                let only = self.trial.first().cloned().unwrap_or_default();
                return if crashed { Outcome::Found(only) } else { Outcome::OnlyTogether(only) };
            }
            Step::Halves => {}
        }
        if crashed {
            self.suspects = self.trial.clone();
            if let [only] = self.trial.as_slice() {
                let own = self.with_needs(&self.trial);
                if self.cleared.iter().all(|c| own.contains(c)) {
                    return Outcome::Found(only.clone()); // nothing else was on
                }
                self.step = Step::Alone;
                return Outcome::ConfirmNext(only.clone());
            }
        } else {
            self.cleared.append(&mut self.trial);
            let cleared = &self.cleared;
            self.suspects.retain(|s| !cleared.contains(s));
            if self.suspects.is_empty() {
                return Outcome::Inconclusive;
            }
        }
        Outcome::Narrowed { suspects: self.suspects.len() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("m{i}")).collect()
    }

    fn session(n: usize) -> Bisect {
        Bisect::new(names(n), BTreeMap::new())
    }

    /// Plays the game: `crashes` says whether it does with these mods switched on.
    fn play(mut b: Bisect, crashes: impl Fn(&[String]) -> bool) -> (Outcome, u32) {
        loop {
            let on = b.start_trial();
            match b.report(crashes(&on)) {
                Outcome::ModsNext { .. } | Outcome::Narrowed { .. } | Outcome::ConfirmNext(_) => {}
                done => return (done, b.round()),
            }
        }
    }

    /// It crashes exactly when every mod in `bad` is switched on.
    fn run(n: usize, bad: &[usize]) -> (Outcome, u32) {
        let bad: Vec<String> = bad.iter().map(|i| format!("m{i}")).collect();
        play(session(n), |on| !bad.is_empty() && bad.iter().all(|x| on.contains(x)))
    }

    #[test]
    fn finds_every_single_culprit_in_log_rounds() {
        for n in 1..=17 {
            for k in 0..n {
                let (out, rounds) = run(n, &[k]);
                assert_eq!(out, Outcome::Found(format!("m{k}")), "n={n} k={k}");
                // one launch without mods first, and one to confirm at the end
                assert!(rounds <= (n as f64).log2().ceil() as u32 + 3, "n={n} k={k} rounds={rounds}");
            }
        }
    }

    #[test]
    fn no_crash_is_inconclusive() {
        assert_eq!(run(5, &[]).0, Outcome::Inconclusive);
    }

    #[test]
    fn a_game_that_crashes_by_itself_blames_no_mod() {
        assert_eq!(play(session(5), |_| true), (Outcome::NotAMod, 1));
    }

    #[test]
    fn a_pair_is_not_blamed_on_the_later_mod_alone() {
        assert_eq!(run(8, &[1, 6]).0, Outcome::OnlyTogether("m6".into()));
    }

    #[test]
    fn a_suspect_is_confirmed_with_what_it_needs() {
        let needs = BTreeMap::from([("m3".to_owned(), vec!["m1".to_owned()]), ("m1".to_owned(), vec!["m0".to_owned()])]);
        let mut b = Bisect::new(names(5), needs);
        let mut last = Vec::new();
        let found = loop {
            last = { let on = b.start_trial(); if on.is_empty() { last } else { on } };
            match b.report(last.contains(&"m3".to_owned()) && b.round() > 1) {
                Outcome::Found(id) => break id,
                Outcome::ModsNext { .. } | Outcome::Narrowed { .. } | Outcome::ConfirmNext(_) => {}
                other => panic!("{other:?}"),
            }
        };
        assert_eq!((found.as_str(), last), ("m3", vec!["m0".to_owned(), "m1".into(), "m3".into()]));
    }

    #[test]
    fn trials_are_prefixes_so_dependencies_come_along() {
        let mut b = session(6);
        assert!(b.start_trial().is_empty(), "first without mods");
        b.report(false);
        assert_eq!(b.start_trial(), names(3));
        b.report(false);
        assert_eq!(b.start_trial(), names(5), "cleared mods stay on, half of the remaining suspects joins");
    }

    #[test]
    fn a_launch_that_never_started_the_game_is_repeated() {
        let mut b = session(6);
        b.start_trial();
        b.report(false);
        let first = b.start_trial();
        b.undo_trial();
        assert_eq!((b.start_trial(), b.round()), (first, 2));
    }

    #[test]
    fn session_is_tied_to_the_mod_set() {
        let b = session(3);
        assert!(b.is_for(&names(3), &BTreeMap::new()));
        assert!(!b.is_for(&names(4), &BTreeMap::new()));
    }
}
