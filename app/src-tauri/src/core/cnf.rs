//! The CNF port and everything forked from it. A fork may bring its own launcher window, scripts and settings, but the program
//! that runs the game is still `larp.exe`, usually in the package's `bin` folder. That is what a CNF port is recognised by, so
//! a fork works without being on any list.
use super::launcher::Launcher;
use std::path::{Path, PathBuf};

/// The program that runs the game inside itself: while it runs, the game does.
pub(crate) const ENGINE: &str = "larp.exe";
/// In the exe of a CNF build that loads `horizon/plugins.list` by itself (its `larp-mods` crate).
const HOSTS_PLUGINS: &[u8] = b"horizon-plugins-list-v1";

/// The folder of the `larp.exe` that `started` (a launcher, or a script) runs: beside it, in `bin` below it (`GimzzyLarp.exe`),
/// or in the `bin` next to its own folder (`tools\play.cmd`).
pub(crate) fn engine_dir(started: &Path) -> Option<PathBuf> {
    let dir = started.parent()?;
    [Some(dir.to_path_buf()), Some(dir.join("bin")), dir.parent().map(|d| d.join("bin"))].into_iter().flatten().find(|d| d.join(ENGINE).is_file())
}

/// Whether the launcher the person uses is a CNF port.
pub(crate) fn is_cnf(launcher: &Launcher) -> bool {
    launcher.started().is_some_and(|f| engine_dir(&f).is_some())
}

/// Whether the engine in this folder loads the listed plugins itself, so it needs no `xinput1_4.dll`.
pub(crate) fn hosts_plugins(engine_dir: &Path) -> bool {
    std::fs::read(engine_dir.join(ENGINE)).is_ok_and(|exe| exe.windows(HOSTS_PLUGINS.len()).any(|w| w == HOSTS_PLUGINS))
}

/// What the person still has to do so that the package knows the game's folder; empty when it does. The package keeps it in
/// `options.ini` (`game_dir = ...`), some forks in `game-dir.txt`.
pub(crate) fn game_dir_note(package: &Path) -> String {
    let read = |name: &str| std::fs::read_to_string(package.join(name)).unwrap_or_default();
    let in_options = read("options.ini").lines().any(|l| l.split_once('=').is_some_and(|(k, v)| k.trim() == "game_dir" && !v.trim().is_empty()));
    let in_own_file = read("game-dir.txt").lines().next().is_some_and(|l| !l.trim_start_matches('\u{feff}').trim().is_empty());
    if in_options || in_own_file {
        return String::new();
    }
    match ["configure.cmd", "tools/configure.cmd"].iter().map(|f| package.join(f)).find(|f| f.is_file()) {
        Some(script) => format!("Run {} once: it asks for the game folder.", script.display().to_string().replace('/', std::path::MAIN_SEPARATOR_STR)),
        None => format!("Start the port in {} once by itself and choose the game folder there.", package.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(engine: &[u8]) -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        for d in ["bin", "tools"] {
            std::fs::create_dir_all(t.path().join(d)).unwrap();
        }
        std::fs::write(t.path().join("bin").join(ENGINE), engine).unwrap();
        t
    }

    #[test]
    fn the_engine_is_found_from_a_forks_own_launcher_its_scripts_and_the_engine_itself() {
        let t = package(b"x");
        for started in ["GimzzyLarp.exe", "bin/larp-launcher.exe", "bin/launch.ps1", "bin/larp.exe", "tools/play.cmd"] {
            assert_eq!(engine_dir(&t.path().join(started)), Some(t.path().join("bin")), "{started}");
        }
        assert_eq!(engine_dir(&t.path().join("bin/sub/deeper/x.exe")), None);
        let other = tempfile::tempdir().unwrap();
        assert_eq!(engine_dir(&other.path().join("OtherPort.exe")), None);
    }

    #[test]
    fn a_build_that_loads_plugins_itself_is_told_by_its_marker() {
        assert!(!hosts_plugins(&package(b"MZ plain build").path().join("bin")));
        assert!(hosts_plugins(&package(b"MZ ..horizon-plugins-list-v1..").path().join("bin")));
        assert!(!hosts_plugins(Path::new("no such folder")));
    }

    #[test]
    fn the_game_folder_is_read_from_either_file_and_the_note_names_the_script_that_is_there() {
        let t = package(b"x");
        assert!(game_dir_note(t.path()).contains("by itself"));
        std::fs::write(t.path().join("tools/configure.cmd"), b"").unwrap();
        assert!(game_dir_note(t.path()).contains("configure.cmd"));
        std::fs::write(t.path().join("options.ini"), "frame_rate = 60\ngame_dir =\n").unwrap();
        std::fs::write(t.path().join("game-dir.txt"), "\u{feff}\r\n").unwrap();
        assert!(!game_dir_note(t.path()).is_empty());
        std::fs::write(t.path().join("game-dir.txt"), "\u{feff}D:\\Game\r\n").unwrap();
        assert!(game_dir_note(t.path()).is_empty());
        std::fs::remove_file(t.path().join("game-dir.txt")).unwrap();
        std::fs::write(t.path().join("options.ini"), "game_dir = D:\\Game\n").unwrap();
        assert!(game_dir_note(t.path()).is_empty());
    }
}
