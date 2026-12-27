//! An `xinput1_4.dll` that sits beside the exe that runs the game (the game port's own exe). Windows loads it instead of
//! the system one; it hands every XInput call on to the real file in System32 and, once the process has started, loads each
//! `.dll` listed in `horizon/plugins.list`. It has no dependencies, so everything it does is in this file.
#![cfg(windows)]
#![allow(non_snake_case, clippy::missing_safety_doc)]

use std::ffi::c_void;
use std::io::Write;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicPtr, AtomicBool, Ordering};

type Handle = *mut c_void;

unsafe extern "system" {
    fn LoadLibraryW(name: *const u16) -> Handle;
    fn LoadLibraryExW(name: *const u16, file: Handle, flags: u32) -> Handle;
    fn GetProcAddress(module: Handle, name: *const u8) -> *mut c_void;
    fn GetSystemDirectoryW(buf: *mut u16, len: u32) -> u32;
    fn GetModuleFileNameW(module: Handle, buf: *mut u16, len: u32) -> u32;
    fn DisableThreadLibraryCalls(module: Handle) -> i32;
}

const DLL_PROCESS_ATTACH: u32 = 1;
/// Look for the plugin's own libraries in the plugin's folder.
const LOAD_WITH_ALTERED_SEARCH_PATH: u32 = 8;

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}

/// The real `xinput1_4.dll`, loaded by full path so that it can never be this file.
fn real() -> Handle {
    static REAL: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    let have = REAL.load(Ordering::Acquire);
    if !have.is_null() {
        return have;
    }
    let mut buf = [0u16; 300];
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    let path = PathBuf::from(std::ffi::OsString::from_wide(&buf[..n.min(buf.len())])).join("xinput1_4.dll");
    let h = unsafe { LoadLibraryW(wide(&path).as_ptr()) };
    REAL.store(h, Ordering::Release);
    h
}

fn target(name: &'static [u8]) -> *mut c_void {
    let h = real();
    if h.is_null() { std::ptr::null_mut() } else { unsafe { GetProcAddress(h, name.as_ptr()) } }
}

/// One exported `xinput1_4.dll` function that calls the same function in the real file with the same arguments.
/// `usize` stands in for every argument and result: on x64 they all travel the same way. The bigger form is for the
/// functions that take more than four arguments (the extras are read from the caller's stack).
macro_rules! forward {
    ($($name:ident: $args:tt),* $(,)?) => {$(
        forward!(@one $name $args);
    )*};
    (@one $name:ident small) => {
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name(a: usize, b: usize, c: usize, d: usize) -> usize {
            let p = target(concat!(stringify!($name), "\0").as_bytes());
            if p.is_null() {
                return 0;
            }
            let f: unsafe extern "system" fn(usize, usize, usize, usize) -> usize = unsafe { std::mem::transmute(p) };
            unsafe { f(a, b, c, d) }
        }
    };
    (@one $name:ident big) => {
        #[unsafe(no_mangle)]
        pub unsafe extern "system" fn $name(a: usize, b: usize, c: usize, d: usize, e: usize, f_: usize, g: usize, h: usize) -> usize {
            let p = target(concat!(stringify!($name), "\0").as_bytes());
            if p.is_null() {
                return 0;
            }
            let f: unsafe extern "system" fn(usize, usize, usize, usize, usize, usize, usize, usize) -> usize = unsafe { std::mem::transmute(p) };
            unsafe { f(a, b, c, d, e, f_, g, h) }
        }
    };
}

// The named exports of XInput 1.4. (The unnamed ones, ordinals 100 to 104, are for the Guide button and are not forwarded.)
forward! {
    XInputGetState: small, XInputSetState: small, XInputGetCapabilities: small, XInputEnable: small,
    XInputGetBatteryInformation: small, XInputGetKeystroke: small, XInputGetAudioDeviceIds: big,
}

fn log(game: &Path, line: &str) {
    let dir = game.join("horizon").join("logs");
    if std::fs::create_dir_all(&dir).is_ok()
        && let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("loader.log"))
    {
        let _ = writeln!(f, "{line}");
    }
}

/// Loads the DLLs named in `horizon/plugins.list` beside the exe `dir` (one path per line, written by HorizonMods in the order
/// the person set). The paths are relative to `dir`, or to the folder a first line `base=<folder>` names (the game's, when the
/// port that runs it lives in another one). One that fails is logged and skipped, one that points outside the base is refused.
/// Returns how many loaded.
pub fn load_list(dir: &Path) -> usize {
    let Ok(list) = std::fs::read_to_string(dir.join("horizon").join("plugins.list")) else {
        log(dir, "no horizon/plugins.list, nothing to load");
        return 0;
    };
    let mut game = dir.to_path_buf();
    let mut loaded = 0;
    for line in list.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(base) = line.strip_prefix("base=") {
            game = PathBuf::from(base);
            continue;
        }
        let inside = !line.starts_with('/') && !line.contains(['\\', ':']) && line.split('/').all(|s| !s.is_empty() && s != "..");
        if !inside {
            log(dir, &format!("refused {line}"));
            continue;
        }
        // LoadLibrary wants backslashes: with others it may not find the plugin's own libraries beside it
        let p = game.join(line.replace('/', "\\"));
        let h = unsafe { LoadLibraryExW(wide(&p).as_ptr(), std::ptr::null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) };
        if h.is_null() {
            log(dir, &format!("failed  {line} (error {})", std::io::Error::last_os_error().raw_os_error().unwrap_or(0)));
        } else {
            log(dir, &format!("loaded  {line}"));
            loaded += 1;
        }
    }
    loaded
}

fn start_plugins() {
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(std::ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
    let exe = PathBuf::from(std::ffi::OsString::from_wide(&buf[..n.min(buf.len())]));
    let Some(game) = exe.parent() else { return };
    let n = load_list(game);
    log(game, &format!("done    {n} plugin(s)"));
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(module: Handle, reason: u32, _reserved: *mut c_void) -> i32 {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if reason == DLL_PROCESS_ATTACH {
        unsafe { DisableThreadLibraryCalls(module) };
        // Loading other libraries inside DllMain can deadlock (the loader lock is held), so it happens on a new thread
        // that starts once DllMain has returned.
        if !STARTED.swap(true, Ordering::SeqCst) {
            std::thread::spawn(start_plugins);
        }
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hz-loader-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn calls_reach_the_real_xinput_dll() {
        let mut state = [0u8; 16];
        let r = unsafe { XInputGetState(0, state.as_mut_ptr() as usize, 0, 0) };
        // 0: a pad is plugged in; 1167: none is. Anything else means the call did not reach the system file.
        assert!(r == 0 || r == 1167, "XInputGetState answered {r}");
    }

    #[test]
    fn listed_plugins_load_in_the_listed_order_and_bad_lines_are_skipped() {
        let game = temp("game");
        let dir = game.join("horizon").join("plugins").join("ann").join("pack");
        std::fs::create_dir_all(&dir).unwrap();
        let sys = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        std::fs::copy(sys.join("winmm.dll"), dir.join("z-good.dll")).unwrap();
        std::fs::write(dir.join("a-broken.dll"), b"not a library").unwrap();
        std::fs::write(
            game.join("horizon").join("plugins.list"),
            "horizon/plugins/ann/pack/z-good.dll\n\n../outside.dll\nC:/Windows/x.dll\nhorizon/plugins/ann/pack/a-broken.dll\n",
        )
        .unwrap();
        assert_eq!(load_list(&game), 1);
        let log = std::fs::read_to_string(game.join("horizon").join("logs").join("loader.log")).unwrap();
        let at = |s: &str| log.find(s).unwrap_or_else(|| panic!("{s} missing in {log}"));
        assert!(at("loaded  horizon/plugins/ann/pack/z-good.dll") < at("refused ../outside.dll") && at("refused C:/Windows/x.dll") < at("failed  horizon/plugins/ann/pack/a-broken.dll"));
        let _ = std::fs::remove_dir_all(&game);
    }

    #[test]
    fn a_base_line_points_the_list_at_the_games_folder_while_the_log_stays_beside_the_exe() {
        let (runner, game) = (temp("runner"), temp("base-game"));
        let sys = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        std::fs::create_dir_all(game.join("horizon")).unwrap();
        std::fs::copy(sys.join("winmm.dll"), game.join("horizon").join("p.dll")).unwrap();
        std::fs::create_dir_all(runner.join("horizon")).unwrap();
        std::fs::write(runner.join("horizon").join("plugins.list"), format!("base={}\nhorizon/p.dll\n", game.display())).unwrap();
        assert_eq!(load_list(&runner), 1);
        assert!(std::fs::read_to_string(runner.join("horizon").join("logs").join("loader.log")).unwrap().contains("loaded  horizon/p.dll"));
        assert!(!game.join("horizon").join("logs").exists());
        let _ = (std::fs::remove_dir_all(&runner), std::fs::remove_dir_all(&game));
    }

    #[test]
    fn no_list_means_nothing_is_loaded() {
        let game = temp("empty");
        assert_eq!(load_list(&game), 0);
        let _ = std::fs::remove_dir_all(&game);
    }
}
