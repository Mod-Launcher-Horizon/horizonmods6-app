//! A test plugin for the plugin loader (`hz-loader`). When the game loads it, it appends one line (the program's name and
//! process id) to `horizon/logs/probe.txt` beside the game's exe, and does nothing else. It exists so the loader can be
//! tried on a real port without a real mod. Pack it with `pack.json` (class plugin, one `pulse` entry) from this commit.
#![cfg(windows)]
#![allow(non_snake_case, clippy::missing_safety_doc)]

use std::ffi::c_void;
use std::io::Write;
use std::os::windows::ffi::OsStringExt;

unsafe extern "system" {
    fn GetModuleFileNameW(module: *mut c_void, buf: *mut u16, len: u32) -> u32;
    fn GetCurrentProcessId() -> u32;
}

const DLL_PROCESS_ATTACH: u32 = 1;

fn game_exe() -> std::path::PathBuf {
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(std::ptr::null_mut(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
    std::path::PathBuf::from(std::ffi::OsString::from_wide(&buf[..n.min(buf.len())]))
}

fn note(exe: &std::path::Path, pid: u32) -> Option<()> {
    let dir = exe.parent()?.join("horizon").join("logs");
    std::fs::create_dir_all(&dir).ok()?;
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("probe.txt")).ok()?;
    writeln!(f, "loader probe loaded in {} (pid {pid})", exe.file_name()?.to_string_lossy()).ok()
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(_module: *mut c_void, reason: u32, _reserved: *mut c_void) -> i32 {
    if reason == DLL_PROCESS_ATTACH {
        let _ = note(&game_exe(), unsafe { GetCurrentProcessId() });
    }
    1
}
