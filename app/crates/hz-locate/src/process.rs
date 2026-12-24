/// Names of running executables; the real implementation is a process snapshot.
pub trait ProcessList {
    fn running_exes(&self) -> Vec<String>;
}

pub fn is_game_running(list: &dyn ProcessList, exe_name: &str) -> bool {
    list.running_exes().iter().any(|n| n.eq_ignore_ascii_case(exe_name))
}

#[cfg(any(windows, target_os = "linux"))]
pub struct SystemProcesses;

/// Linux: the game is a Windows program under Proton or Wine, so the name is the program in the command line (the kernel's
/// own process name is cut at 15 characters). A native program, such as the engine of a Linux core, is known by the file it was
/// started from. Processes of other users are skipped silently.
#[cfg(target_os = "linux")]
impl ProcessList for SystemProcesses {
    fn running_exes(&self) -> Vec<String> {
        let mut names = Vec::new();
        for entry in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
            if !entry.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            let Ok(raw) = std::fs::read(entry.path().join("cmdline")) else { continue };
            if let Some(file) = std::fs::read_link(entry.path().join("exe")).ok().and_then(|exe| exe.file_name().map(|n| n.to_string_lossy().into_owned())) {
                // the kernel marks a program that was replaced (updated) while it runs
                names.push(file.trim_end_matches(" (deleted)").to_owned());
            }
            // every argument of Wine/Proton processes may hold the exe (wine game_scarlett_master.exe), so list them all by their file name
            for arg in raw.split(|b| *b == 0).filter(|a| !a.is_empty()) {
                let arg = String::from_utf8_lossy(arg);
                if let Some(file) = arg.rsplit(['/', '\\']).next().filter(|f| f.to_lowercase().ends_with(".exe")) {
                    names.push(file.to_owned());
                }
            }
        }
        names
    }
}

#[cfg(windows)]
impl ProcessList for SystemProcesses {
    fn running_exes(&self) -> Vec<String> {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
        };
        let mut names = Vec::new();
        // SAFETY: the snapshot handle is valid until closed below; the entry struct is sized as the API requires.
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return names };
            let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut ok = Process32FirstW(snap, &mut entry).is_ok();
            while ok {
                let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                names.push(String::from_utf16_lossy(&entry.szExeFile[..len]));
                ok = Process32NextW(snap, &mut entry).is_ok();
            }
            let _ = CloseHandle(snap);
        }
        names
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(Vec<String>);
    impl ProcessList for Fake {
        fn running_exes(&self) -> Vec<String> {
            self.0.clone()
        }
    }

    #[test]
    fn case_insensitive_match() {
        let l = Fake(vec!["explorer.exe".into(), "game_scarlett_master.EXE".into()]);
        assert!(is_game_running(&l, "game_scarlett_master.exe"));
        assert!(!is_game_running(&l, "other.exe"));
    }

    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn system_list_contains_this_test_process() {
        let me = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        assert!(is_game_running(&SystemProcesses, &me));
    }
}
