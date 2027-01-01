//! Who starts the game and who is still open when it ends: launches whose programs end when the test says so.
use super::*;
use std::sync::mpsc::{Receiver, Sender, channel};

/// A program that ends when the other side says how, and never when it says nothing.
struct Told(Receiver<bool>);

impl GameProcess for Told {
    fn wait_success(&mut self) -> bool {
        self.0.recv().unwrap_or(false)
    }
}

/// Keeps the other side of every program started.
#[derive(Default)]
struct Starts(Mutex<Vec<Sender<bool>>>);

impl Spawner for Starts {
    fn spawn(&self, _: &hz_locate::LaunchPlan) -> std::io::Result<Box<dyn GameProcess>> {
        let (end, told) = channel();
        lock(&self.0).push(end);
        Ok(Box::new(Told(told)))
    }
    fn ask(&self, _: &hz_locate::LaunchPlan, _: std::time::Duration) -> std::io::Result<Vec<u8>> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

/// The programs that run, and whether anybody has looked since they changed.
#[derive(Default)]
struct Shown(Mutex<(Vec<String>, bool)>);

impl ProcessList for Shown {
    fn running_exes(&self) -> Vec<String> {
        let mut shown = lock(&self.0);
        shown.1 = true;
        shown.0.clone()
    }
}

struct Play {
    _env: Env,
    b: Arc<Backend>,
    starts: Arc<Starts>,
    shown: Arc<Shown>,
}

impl Play {
    /// One mod is switched on; the game is started by itself, or through a launcher of the person.
    fn new(through_launcher: bool) -> Self {
        let e = Env::new();
        e.mod_on("ann/one", "1.0.0", "a.cfg");
        let (starts, shown) = (Arc::new(Starts::default()), Arc::new(Shown::default()));
        let deps = Deps {
            notifier: e.rec.clone(),
            api: e.api.clone(),
            http: e.http.clone(),
            clock: e.clock.clone(),
            procs: shown.clone(),
            probe: Arc::new(DiskProbe(e.scratch.path().join("pd"))),
            spawner: starts.clone(),
            verifier: Verifier::embedded().unwrap(),
            index_verifier: hz_index::IndexVerifier::new(&[]).unwrap(),
            keys: Arc::new(super::super::keyring::NoKeyStore),
        };
        let b = Backend::open(&e.root, deps).unwrap();
        b.rescan().unwrap();
        if through_launcher {
            let tool = e.scratch.path().join("store.exe");
            std::fs::write(&tool, b"tool").unwrap();
            b.launcher_set(tool.to_str().unwrap(), "", false).unwrap();
        }
        Self { _env: e, b, starts, shown }
    }

    /// The game runs, and whoever watches it has seen that.
    fn game_starts(&self) {
        *lock(&self.shown.0) = (vec!["Game.exe".into()], false);
        wait_until("a look at the game", || lock(&self.shown.0).1);
    }

    fn game_ends(&self) {
        lock(&self.shown.0).0.clear();
    }

    /// The last program started ends.
    fn end(&self, ok: bool) {
        lock(&self.starts.0).last().unwrap().send(ok).unwrap();
    }

    fn over(&self) -> (LaunchPhase, String) {
        wait_idle(&self.b);
        let s = self.b.launch_state();
        (s.phase, s.message)
    }
}

#[test]
fn a_launcher_that_stays_open_does_not_keep_the_launch_going_after_the_game() {
    let p = Play::new(true);
    for _ in 0..2 {
        p.b.launch(LaunchMode::Modded).unwrap();
        p.game_starts();
        assert!(matches!(p.b.launch_state().phase, LaunchPhase::Running));
        // the game is closed, its launcher goes on in the tray; the next launch is possible all the same
        p.game_ends();
        let (phase, said) = p.over();
        assert!(matches!(phase, LaunchPhase::Idle) && said == "The game was closed.", "{said}");
    }
    assert_eq!(lock(&p.starts.0).len(), 2);
}

#[test]
fn a_game_that_was_seen_is_not_said_to_have_never_shown_up() {
    let p = Play::new(true);
    p.b.launch(LaunchMode::Modded).unwrap();
    p.game_starts();
    p.game_ends();
    p.end(false); // the launcher ends with the game, soon after both started
    let (phase, said) = p.over();
    assert!(matches!(phase, LaunchPhase::Idle) && said == "The game was closed.", "{said}");
}

#[test]
fn a_game_that_its_store_starts_again_is_followed_and_its_first_end_is_no_crash() {
    for (mode, ok) in [(LaunchMode::Modded, true), (LaunchMode::Modded, false), (LaunchMode::Safe, false)] {
        let p = Play::new(false);
        p.b.launch(mode).unwrap();
        // the store ends the game it did not start itself, often with an error, and starts it again
        lock(&p.shown.0).0 = vec!["Game.exe".into()];
        p.end(ok);
        p.game_starts();
        assert!(matches!(p.b.launch_state().phase, LaunchPhase::Running), "{mode:?} {ok}");
        assert!(p.b.launch(LaunchMode::Stock).is_err(), "the game is there, nothing else starts");
        p.game_ends();
        let (_, said) = p.over();
        assert!(said.starts_with(if mode == LaunchMode::Safe { "The game ran and closed normally without mods" } else { "The game was closed." }), "{mode:?} {ok} {said}");
    }
}

#[test]
fn a_game_that_ends_at_once_and_is_not_started_again_crashed() {
    let p = Play::new(false);
    p.b.launch(LaunchMode::Modded).unwrap();
    p.end(false);
    let (phase, said) = p.over();
    assert!(matches!(phase, LaunchPhase::Failed) && said.contains("stopped with an error"), "{said}");
}

#[test]
fn what_a_core_says_when_it_gives_up_on_a_running_game_is_told() {
    for own_launcher in [false, true] {
        let e = Env::new();
        e.b.ports_use_folder("", core_package(&e, if own_launcher { r#","start":{"program":"Own.exe"}"# } else { "" }).to_str().unwrap()).unwrap();
        e.mod_on("ann/one", "1.0.0", "a.cfg");
        let exe = json!({"event": "started", "game": e.game.join("Game.exe")});
        *lock(&e.spawner.core) = (r#"{"api":1,"ok":true}"#.into(), format!("{exe}\n{}\n", r#"{"event":"error","message":"The graphics card stopped answering."}"#));
        for (nth, mode) in [LaunchMode::Modded, LaunchMode::Stock, LaunchMode::Safe].into_iter().enumerate() {
            e.b.launch(mode).unwrap();
            wait_idle(&e.b);
            let state = e.b.launch_state();
            let why = "Other core reported an error after the game had started. The graphics card stopped answering.";
            assert_eq!(e.b.notices_unread().unwrap().iter().filter(|n| n.body == why).count(), nth + 1, "{own_launcher} {mode:?} {state:?}");
            if mode != LaunchMode::Safe {
                assert!(state.phase == LaunchPhase::Failed && state.message == why, "{own_launcher} {mode:?} {state:?}");
            } else {
                // a launcher that closed says nothing about the game, so this round of Safe launch does not count
                assert_eq!(state.message.contains("Launch Safe again"), !own_launcher, "{state:?}");
            }
        }
    }
}

#[test]
fn a_safe_launch_in_which_the_game_ran_for_a_moment_says_so_and_does_not_count() {
    let p = Play::new(true);
    for _ in 0..2 {
        p.b.launch(LaunchMode::Safe).unwrap();
        p.game_starts();
        p.game_ends();
        p.end(true);
        let (phase, said) = p.over();
        assert!(phase == LaunchPhase::Failed && said.contains("only a moment") && !said.contains("did not show up"), "{said}");
        assert_eq!(p.b.notices_unread().unwrap().last().unwrap().body, said);
    }
    // a longer round counts: it is still the first one, without mods
    p.b.launch(LaunchMode::Safe).unwrap();
    p.game_starts();
    std::thread::sleep(std::time::Duration::from_secs(1));
    p.game_ends();
    p.end(true);
    let (_, said) = p.over();
    assert!(said.starts_with("The game ran and closed normally without mods"), "{said}");
}

/// A game that crashed at once is waited for, because its store may start it again. Whoever resets and starts anew in that time
/// has one launch, which ends as its own game does.
#[test]
fn after_a_reset_the_next_launch_is_the_only_one_that_is_watched() {
    for (through_launcher, mode) in [(false, LaunchMode::Modded), (false, LaunchMode::Safe), (true, LaunchMode::Modded)] {
        let p = Play::new(through_launcher);
        p.b.launch(mode).unwrap();
        if !through_launcher {
            p.end(false);
            wait_until("the wait for the store", || p.b.launch_state().message.contains("in case its store starts it again"));
        }
        p.b.reset_to_stock().unwrap();
        p.b.launch(mode).unwrap();
        let before = p._env.events("launch").len();
        lock(&p.shown.0).0 = vec!["Game.exe".into()];
        std::thread::sleep(std::time::Duration::from_millis(100));
        p.game_ends();
        std::thread::sleep(std::time::Duration::from_millis(300)); // the first watcher, if there still is one, is done now
        p.end(false);
        p.over();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let told: Vec<String> = p._env.events("launch").split_off(before).iter().map(|v| v["message"].as_str().unwrap().to_owned()).filter(|m| !m.contains("store starts it again")).collect();
        let end = match (through_launcher, mode) {
            (true, _) => "The game was closed.",
            (_, LaunchMode::Safe) => "The game crashes without any mods too",
            _ => "The game stopped with an error",
        };
        assert!(told.len() == 1 && told[0].starts_with(end), "{through_launcher} {mode:?} {told:?}");
    }
}
