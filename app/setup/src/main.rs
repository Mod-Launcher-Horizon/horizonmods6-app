//! HorizonMods setup. The visible part is a branded window; the work is done by the signed NSIS installer embedded in this file,
//! run silently in the background. shortcut: progress is estimated, because a silent NSIS run reports nothing until it exits.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::Serialize;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, WindowEvent};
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
    Some(inside(dir).display().to_string())
}

/// Picking a parent folder installs into a HorizonMods folder inside it, unless it already is one. Windows takes "horizonmods"
/// for the same name.
fn inside(dir: PathBuf) -> PathBuf {
    if dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("HorizonMods")) { dir } else { dir.join("HorizonMods") }
}

/// What is wrong with the path of a folder, before anything is tried there.
fn path_trouble(location: &str) -> Option<&'static str> {
    // NSIS reads /D= raw to the end of the command line, so the path must be absolute and free of quotes.
    if !std::path::Path::new(location).is_absolute() || location.contains('"') {
        return Some("Choose a normal folder on a local drive.");
    }
    (location.encode_utf16().count() > 200).then_some("The path of this folder is too long (200 characters at most). Choose a folder closer to the start of the drive.")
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
    if let Some(why) = path_trouble(&location) {
        return Err(why.into());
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
                BUSY.store(false, Ordering::SeqCst);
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
        .on_window_event(|_, event| {
            // The installer would go on without a window, and what was chosen here would be lost.
            if let WindowEvent::CloseRequested { api, .. } = event
                && BUSY.load(Ordering::SeqCst)
            {
                api.prevent_close();
            }
        })
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![default_location, has_payload, choose_location, start_install, launch])
        .run(tauri::generate_context!())
        .expect("setup window failed");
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

#[cfg(test)]
mod path_tests {
    use super::{inside, path_trouble};
    use std::path::PathBuf;

    #[test]
    fn the_picked_folder_is_used_as_it_is_in_any_letter_case_and_a_long_path_is_named_as_such() {
        let root = std::env::temp_dir();
        for (picked, used) in [("HorizonMods", "HorizonMods"), ("horizonmods", "horizonmods"), ("Games", "Games/HorizonMods")] {
            assert_eq!(inside(root.join(picked)), root.join(used));
        }
        let of = |n: usize| PathBuf::from(format!("{}{}", if cfg!(windows) { "C:\\" } else { "/" }, "\u{fc}".repeat(n))).display().to_string();
        assert_eq!(path_trouble(&of(190)), None, "letters are counted, not bytes");
        assert!(path_trouble(&of(210)).unwrap().contains("too long"));
        assert!(path_trouble("Games").unwrap().contains("normal folder"));
    }
}
