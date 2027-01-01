//! HorizonMods setup. The visible part is a branded window; the work is done by the signed NSIS installer embedded in this file,
//! run silently in the background. shortcut: progress is estimated, because a silent NSIS run reports nothing until it exits.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use tauri_plugin_dialog::DialogExt;

static PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.exe"));
static BUSY: AtomicBool = AtomicBool::new(false);

#[derive(Serialize, Clone)]
struct Progress {
    fraction: f32,
    done: bool,
    error: Option<String>,
}

fn default_dir() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_else(|_| "C:\\".into())).join("HorizonMods")
}

#[tauri::command]
fn default_location() -> String {
    default_dir().display().to_string()
}

#[tauri::command]
fn has_payload() -> bool {
    !PAYLOAD.is_empty()
}

#[tauri::command]
async fn choose_location(app: AppHandle) -> Option<String> {
    let picked = tauri::async_runtime::spawn_blocking(move || app.dialog().file().blocking_pick_folder()).await.ok()??;
    let dir = picked.into_path().ok()?;
    // Picking a parent folder installs into a HorizonMods folder inside it, unless it already is one.
    Some(if dir.file_name().is_some_and(|n| n == "HorizonMods") { dir } else { dir.join("HorizonMods") }.display().to_string())
}

/// Whether files can be put into `dir`. A folder made to find out is taken away again.
fn can_write(dir: &Path) -> bool {
    let missing: Vec<&Path> = dir.ancestors().take_while(|d| !d.exists()).collect();
    let probe = dir.join(format!("setup-{}.tmp", std::process::id()));
    let ok = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&probe, [0])).is_ok();
    let _ = std::fs::remove_file(&probe);
    for made in missing {
        let _ = std::fs::remove_dir(made);
    }
    ok
}

fn fail(app: &AppHandle, msg: &str) {
    let _ = app.emit("setup://progress", Progress { fraction: 0.0, done: false, error: Some(msg.to_owned()) });
}

#[tauri::command]
fn start_install(app: AppHandle, location: String, loader: bool) -> Result<(), String> {
    if PAYLOAD.is_empty() {
        return Err("This setup file was built without the installer inside it.".into());
    }
    let dir = PathBuf::from(&location);
    // NSIS reads /D= raw to the end of the command line, so the path must be absolute and free of quotes.
    if !dir.is_absolute() || location.contains('"') || location.len() > 200 {
        return Err("Choose a normal folder on a local drive.".into());
    }
    if !can_write(&dir) {
        return Err(format!("Nothing can be written to {location}. Choose another folder: one inside your own user folder always works."));
    }
    if BUSY.swap(true, Ordering::SeqCst) {
        return Err("Setup is already running.".into());
    }
    std::thread::spawn(move || {
        let tmp = std::env::temp_dir().join(format!("HorizonMods-payload-{}.exe", std::process::id()));
        let result = (|| -> Result<(), String> {
            std::fs::write(&tmp, PAYLOAD).map_err(|_| "Could not prepare the installer in your temporary folder.".to_owned())?;
            let mut child = silent_install(&tmp, &dir).spawn().map_err(|_| "Could not start the installer.".to_owned())?;
            let started = Instant::now();
            loop {
                if let Some(status) = child.try_wait().map_err(|_| "Lost track of the installer.".to_owned())? {
                    return if status.success() { Ok(()) } else { Err(stopped(status.code(), &dir)) };
                }
                // eases toward 90% so the bar keeps moving without promising a time
                let t = started.elapsed().as_secs_f32();
                let _ = app.emit("setup://progress", Progress { fraction: 0.9 * (1.0 - (-t / 6.0).exp()), done: false, error: None });
                std::thread::sleep(Duration::from_millis(120));
            }
        })();
        let _ = std::fs::remove_file(&tmp);
        match result {
            Ok(()) => {
                // the app reads this once on its first start and offers the list of mod loaders
                if loader {
                    let _ = std::fs::write(dir.join("setup.json"), r#"{"loader":true}"#);
                }
                let _ = app.emit("setup://progress", Progress { fraction: 1.0, done: true, error: None });
            }
            Err(e) => {
                BUSY.store(false, Ordering::SeqCst);
                fail(&app, &e);
            }
        }
    });
    Ok(())
}

#[tauri::command]
fn launch(location: String) -> Result<(), String> {
    let exe = PathBuf::from(location).join("hz-app.exe");
    if !exe.is_file() {
        return Err("HorizonMods was installed, but its program file was not found.".into());
    }
    Command::new(exe).spawn().map(|_| ()).map_err(|_| "Could not start HorizonMods.".to_owned())
}

/// Why the installer ended without installing, in words that say what to do. It runs without a window, so its own message is not
/// seen; its exit code is 2 when it gave up itself, which it does when a file can't be written.
fn stopped(code: Option<i32>, dir: &std::path::Path) -> String {
    if code == Some(2) {
        return format!(
            "The files could not be written to {}. Most often the disk is full, or another program (a virus scanner, a backup) is using HorizonMods right now. Make room or wait a moment, then try again. Nothing was changed on your game.",
            dir.display()
        );
    }
    let code = code.map_or(String::new(), |c| format!(" (code {c})"));
    format!("The installer was stopped before it finished{code}. A virus scanner can do that. Nothing was changed on your game.")
}

#[cfg(test)]
mod stopped_tests {
    use super::stopped;
    use std::path::Path;

    #[test]
    fn a_failed_installation_says_what_to_do() {
        let held = stopped(Some(2), Path::new("D:/Games/HorizonMods"));
        assert!(held.contains("D:/Games/HorizonMods") && held.contains("disk is full") && held.contains("virus scanner"), "{held}");
        let ended = stopped(Some(5), Path::new("D:/Games/HorizonMods"));
        assert!(ended.contains("code 5") && !ended.contains("disk is full"), "{ended}");
        assert!(stopped(None, Path::new("D:/")).contains("was stopped"));
    }
}

/// NSIS takes `/D=` as everything after it, unquoted, and only as the last thing on the line. An ordinary argument with a
/// space in it gets quotes, which NSIS does not see as `/D=`: the program would go to the default folder instead.
fn silent_install(installer: &Path, dir: &Path) -> Command {
    let mut command = Command::new(installer);
    command.arg("/S");
    #[cfg(windows)]
    std::os::windows::process::CommandExt::raw_arg(&mut command, format!("/D={}", dir.display()));
    #[cfg(not(windows))]
    command.arg(format!("/D={}", dir.display()));
    command
}

/// The setup file is run from the Downloads folder, where anything may lie beside it. Windows looks in a program's own folder
/// before its own, so without this a DLL that a web page left there would run inside setup.
#[cfg(windows)]
fn only_system_dlls() {
    use windows::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories};
    // SAFETY: takes a flag, no pointers. It cannot fail with this flag on the Windows versions the launcher supports.
    let _ = unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
}

fn main() {
    #[cfg(windows)]
    only_system_dlls();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![default_location, has_payload, choose_location, start_install, launch])
        .run(tauri::generate_context!())
        .expect("setup window failed");
}

#[cfg(test)]
mod folder_tests {
    use super::can_write;

    #[test]
    fn a_folder_is_tried_before_anything_is_installed() {
        let t = std::env::temp_dir().join(format!("hz-setup-folder-{}", std::process::id()));
        std::fs::create_dir_all(&t).unwrap();
        assert!(can_write(&t.join("Spiele \u{fc} \u{1f3ae}/a/HorizonMods")));
        assert!(can_write(&t));
        assert_eq!(std::fs::read_dir(&t).unwrap().count(), 0, "trying leaves nothing behind");
        std::fs::write(t.join("file"), "mine").unwrap();
        assert!(!can_write(&t.join("file")) && !can_write(&t.join("file/HorizonMods")));
        assert_eq!(std::fs::read(t.join("file")).unwrap(), b"mine");
        #[cfg(windows)]
        if let Some(gone) = ('D'..='Z').map(|d| std::path::PathBuf::from(format!("{d}:\\"))).find(|d| !d.exists()) {
            assert!(!can_write(&gone.join("HorizonMods")));
        }
        std::fs::remove_dir_all(&t).unwrap();
    }
}

#[cfg(all(test, windows))]
mod tests {
    use windows::Win32::System::LibraryLoader::LoadLibraryW;
    use windows::core::w;

    #[test]
    fn a_dll_beside_the_program_is_not_loaded() {
        let beside = std::env::current_exe().unwrap().with_file_name("hz-beside.dll");
        std::fs::copy(r"C:\Windows\System32\version.dll", &beside).unwrap();
        super::only_system_dlls();
        // SAFETY: a copy of a Windows DLL under another name, which nothing calls into.
        let (planted, system) = unsafe { (LoadLibraryW(w!("hz-beside.dll")), LoadLibraryW(w!("version.dll"))) };
        let _ = std::fs::remove_file(&beside);
        assert!(planted.is_err());
        assert!(system.is_ok());
    }
}
