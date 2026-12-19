//! Safe Launch: find the mod that crashes the game by switching mods on in halves across launches.
//!
//! `order` is the planned Sequence, so a mod's dependencies always sit before it. Trials are
//! always a prefix of the suspects, which keeps every trial closed under dependencies.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bisect {
    all: Vec<String>,
    cleared: Vec<String>,
    suspects: Vec<String>,
    trial: Vec<String>,
    round: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Keep going: this many mods are still under suspicion.
    Narrowed { suspects: usize },
    Found(String),
    /// Every group ran fine, so no single mod explains the crash.
    Inconclusive,
}

impl Bisect {
    pub fn new(order: Vec<String>) -> Self {
        Self { suspects: order.clone(), all: order, cleared: Vec::new(), trial: Vec::new(), round: 0 }
    }

    /// A session only continues while the set of enabled mods is the same as when it began.
    pub fn is_for(&self, order: &[String]) -> bool {
        self.all == order
    }

    pub fn round(&self) -> u32 {
        self.round
    }

    pub fn trial_len(&self) -> usize {
        self.trial.len()
    }

    /// The mods to switch on for the next launch, in Sequence order: everything cleared so far plus the next group.
    pub fn start_trial(&mut self) -> Vec<String> {
        let n = self.suspects.len();
        self.trial = self.suspects[..if n <= 1 { n } else { n.div_ceil(2) }].to_vec();
        self.round += 1;
        self.all.iter().filter(|i| self.cleared.contains(i) || self.trial.contains(i)).cloned().collect()
    }

    pub fn report(&mut self, crashed: bool) -> Outcome {
        if crashed {
            if let [only] = self.trial.as_slice() {
                return Outcome::Found(only.clone());
            }
            self.suspects = self.trial.clone();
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

    /// Plays the game: it crashes exactly when every mod in `bad` is switched on.
    fn run(n: usize, bad: &[usize]) -> (Outcome, u32) {
        let bad: Vec<String> = bad.iter().map(|i| format!("m{i}")).collect();
        let mut b = Bisect::new(names(n));
        loop {
            let on = b.start_trial();
            let crashed = !bad.is_empty() && bad.iter().all(|x| on.contains(x));
            match b.report(crashed) {
                Outcome::Narrowed { .. } => {}
                done => return (done, b.round()),
            }
        }
    }

    #[test]
    fn finds_every_single_culprit_in_log_rounds() {
        for n in 1..=17 {
            for k in 0..n {
                let (out, rounds) = run(n, &[k]);
                assert_eq!(out, Outcome::Found(format!("m{k}")), "n={n} k={k}");
                assert!(rounds <= (n as f64).log2().ceil() as u32 + 1, "n={n} k={k} rounds={rounds}");
            }
        }
    }

    #[test]
    fn no_crash_is_inconclusive() {
        assert_eq!(run(5, &[]).0, Outcome::Inconclusive);
    }

    #[test]
    fn a_pair_is_attributed_to_the_later_mod() {
        assert_eq!(run(8, &[1, 6]).0, Outcome::Found("m6".into()));
    }

    #[test]
    fn trials_are_prefixes_so_dependencies_come_along() {
        let mut b = Bisect::new(names(6));
        assert_eq!(b.start_trial(), names(3));
        b.report(false);
        assert_eq!(b.start_trial(), names(5), "cleared mods stay on, half of the remaining suspects joins");
    }

    #[test]
    fn session_is_tied_to_the_mod_set() {
        let b = Bisect::new(names(3));
        assert!(b.is_for(&names(3)));
        assert!(!b.is_for(&names(4)));
    }
}
