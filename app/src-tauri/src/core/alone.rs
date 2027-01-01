//! One running HorizonMods for each data folder. The single-instance plugin hands a second start over to the first, but Windows
//! does not let an ordinary start see one that runs as administrator. Two on one data folder break each other's downloads and
//! clear away each other's unfinished work, so the second one stops here, before it reads or changes anything.
use crate::error::invalid;
use super::Res;
use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;
use std::time::{Duration, Instant};

/// How long a start waits for one that is just closing, as after an update.
pub(crate) const WAIT: Duration = Duration::from_secs(5);

/// The data folder is this program's while this is kept. The system lets go of it when the program ends, also in a crash.
#[derive(Debug)]
pub(crate) struct Alone(#[allow(dead_code)] Option<File>);

pub(crate) fn alone(root: &Path, wait: Duration) -> Res<Alone> {
    // what is wrong with the folder is said when it is opened for real
    let file = std::fs::create_dir_all(root).and_then(|()| OpenOptions::new().create(true).write(true).truncate(false).open(root.join("running.lock")));
    let Ok(file) = file else { return Ok(Alone(None)) };
    let began = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Alone(Some(file))),
            Err(TryLockError::WouldBlock) if began.elapsed() < wait => std::thread::sleep(Duration::from_millis(100)),
            Err(TryLockError::WouldBlock) => {
                return Err(invalid("HorizonMods is already open, perhaps started as administrator, so this second one closes again. Use the one that is open. If you can't see its window, look for its icon next to the clock, or end hz-app in the Task Manager."));
            }
            // a folder whose file system has no locks must not keep the app from starting
            Err(TryLockError::Error(_)) => return Ok(Alone(None)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOLD: &str = "HZ_TEST_HOLD_DATA_FOLDER";

    /// Only does something in the process the test below starts: it is the HorizonMods that is open already.
    #[test]
    fn holds_the_data_folder_for_the_other_test() {
        if let Some(root) = std::env::var_os(HOLD) {
            let _kept = alone(Path::new(&root), Duration::ZERO).unwrap();
            std::fs::write(Path::new(&root).join("held"), "").unwrap();
            std::thread::sleep(Duration::from_secs(60));
        }
    }

    #[test]
    fn a_second_launcher_on_the_same_data_folder_stops_and_one_after_a_crash_starts() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("data");
        let mut first = std::process::Command::new(std::env::current_exe().unwrap()).args(["holds_the_data_folder_for_the_other_test"]).env(HOLD, &root).stdout(std::process::Stdio::null()).spawn().unwrap();
        let began = Instant::now();
        while !root.join("held").exists() && began.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let second = alone(&root, Duration::from_millis(200)).map_err(|e| crate::error::user_message(&e));
        let other_folder = alone(&dir.path().join("other"), Duration::ZERO).is_ok_and(|a| a.0.is_some());
        // ended without a chance to tidy up, while the next start is already waiting
        let waits = std::thread::spawn(move || alone(&root, WAIT).is_ok_and(|a| a.0.is_some()));
        std::thread::sleep(Duration::from_millis(300));
        first.kill().unwrap();
        first.wait().unwrap();
        assert!(second.as_ref().is_err_and(|e| e.contains("already open")), "{second:?}");
        assert!(other_folder);
        assert!(waits.join().unwrap(), "the lock went with the program that held it");
    }
}
