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

/// The folder of the `UninstallString` the installer wrote, when the program is still there.
fn folder_of(uninstall: &str) -> Option<PathBuf> {
    let dir = Path::new(uninstall.trim().trim_matches('"')).parent()?;
    dir.join("hz-app.exe").is_file().then(|| dir.to_path_buf())
}

/// Where HorizonMods is installed already. A second copy elsewhere would leave the first one behind with nothing to remove it.
#[cfg(windows)]
fn installed_dir() -> Option<PathBuf> {
    let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\HorizonMods").ok()?;
    folder_of(&key.get_value::<String, _>("UninstallString").ok()?)
}
#[cfg(not(windows))]
fn installed_dir() -> Option<PathBuf> {
    None
}

#[tauri::command]
fn default_location() -> String {
    installed_dir().unwrap_or_else(default_dir).display().to_string()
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
                    return if status.success() { Ok(()) } else { Err("The installer stopped before it finished. Nothing was changed on your game.".to_owned()) };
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

/// NSIS takes `/D=` as everything after it, unquoted, and only as the last thing on the line. An ordinary argument with a
/// space in it gets quotes, which NSIS does not see as `/D=`: the program would go to the default folder instead.
fn silent_install(installer: &std::path::Path, dir: &std::path::Path) -> Command {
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
mod place_tests {
    use super::folder_of;

    #[test]
    fn the_folder_it_is_installed_in_is_offered_while_it_is_there() {
        let t = std::env::temp_dir().join(format!("hz setup place {}", std::process::id()));
        std::fs::create_dir_all(&t).unwrap();
        let written = format!("\"{}\"", t.join("uninstall.exe").display()); // as the installer writes it, with quotes
        assert_eq!(folder_of(&written), None, "the program is gone");
        std::fs::write(t.join("hz-app.exe"), "").unwrap();
        assert_eq!(folder_of(&written), Some(t.clone()));
        assert_eq!(folder_of(&written.replace('"', "")), Some(t.clone()));
        assert_eq!(folder_of(""), None);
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
