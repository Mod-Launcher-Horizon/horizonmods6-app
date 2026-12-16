//! A `version.dll` that sits beside the game's exe. Windows loads it instead of the system one; it hands every
//! `version.dll` call on to the real file in System32 and, once the game has started, loads each `.dll` in
//! `horizon/plugins/`. It has no dependencies, so everything it does is in this file.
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

/// The real `version.dll`, loaded by full path so that it can never be this file.
fn real() -> Handle {
    static REAL: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
    let have = REAL.load(Ordering::Acquire);
    if !have.is_null() {
        return have;
    }
    let mut buf = [0u16; 300];
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    let path = PathBuf::from(std::ffi::OsString::from_wide(&buf[..n.min(buf.len())])).join("version.dll");
    let h = unsafe { LoadLibraryW(wide(&path).as_ptr()) };
    REAL.store(h, Ordering::Release);
    h
}

fn target(name: &'static [u8]) -> *mut c_void {
    let h = real();
    if h.is_null() { std::ptr::null_mut() } else { unsafe { GetProcAddress(h, name.as_ptr()) } }
}

/// One exported `version.dll` function that calls the same function in the real file with the same arguments.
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

forward! {
    GetFileVersionInfoA: small, GetFileVersionInfoW: small, GetFileVersionInfoByHandle: small,
    GetFileVersionInfoSizeA: small, GetFileVersionInfoSizeW: small,
    GetFileVersionInfoExA: big, GetFileVersionInfoExW: big,
    GetFileVersionInfoSizeExA: small, GetFileVersionInfoSizeExW: small,
    VerFindFileA: big, VerFindFileW: big, VerInstallFileA: big, VerInstallFileW: big,
    VerLanguageNameA: small, VerLanguageNameW: small, VerQueryValueA: small, VerQueryValueW: small,
}

fn log(game: &Path, line: &str) {
    let dir = game.join("horizon").join("logs");
    if std::fs::create_dir_all(&dir).is_ok()
        && let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("loader.log"))
    {
        let _ = writeln!(f, "{line}");
    }
}

/// Loads every `.dll` directly inside `plugins`, in name order; one that fails is logged and skipped.
/// Returns how many loaded.
pub fn load_plugins(game: &Path, plugins: &Path) -> usize {
    let mut found: Vec<PathBuf> = std::fs::read_dir(plugins)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dll")))
        .collect();
    found.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()));
    let mut loaded = 0;
    for p in found {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let h = unsafe { LoadLibraryExW(wide(&p).as_ptr(), std::ptr::null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH) };
        if h.is_null() {
            log(game, &format!("failed  {name} (error {})", std::io::Error::last_os_error().raw_os_error().unwrap_or(0)));
        } else {
            log(game, &format!("loaded  {name}"));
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
    let plugins = game.join("horizon").join("plugins");
    if plugins.is_dir() {
        let n = load_plugins(game, &plugins);
        log(game, &format!("done    {n} plugin(s)"));
    }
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
    fn calls_reach_the_real_version_dll() {
        let sys = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32").join("kernel32.dll");
        let size = unsafe { GetFileVersionInfoSizeW(wide(&sys).as_ptr() as usize, 0, 0, 0) };
        assert!(size > 0, "kernel32.dll carries version information");
    }

    #[test]
    fn plugins_load_in_name_order_and_a_broken_one_is_skipped() {
        let game = temp("game");
        let plugins = game.join("horizon").join("plugins");
        std::fs::create_dir_all(&plugins).unwrap();
        let real = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32").join("winmm.dll");
        std::fs::copy(&real, plugins.join("b-good.dll")).unwrap();
        std::fs::write(plugins.join("a-broken.dll"), b"not a library").unwrap();
        std::fs::write(plugins.join("notes.txt"), b"ignored").unwrap();
        assert_eq!(load_plugins(&game, &plugins), 1);
        let log = std::fs::read_to_string(game.join("horizon").join("logs").join("loader.log")).unwrap();
        let (broken, good) = (log.find("failed  a-broken.dll").unwrap(), log.find("loaded  b-good.dll").unwrap());
        assert!(broken < good && !log.contains("notes.txt"));
        let _ = std::fs::remove_dir_all(&game);
    }
}
