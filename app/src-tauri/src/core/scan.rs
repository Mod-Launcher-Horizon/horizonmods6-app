//! Asks Windows Defender to scan one file the person picked (`MpCmdRun.exe`, which ships with Windows). The scan is local:
//! the file is not uploaded anywhere and nothing is removed (`-DisableRemediation`).
use super::dto::ScanResult;
use super::{Backend, Res};
use crate::error::invalid;
use std::path::{Path, PathBuf};

/// The newest platform copy of `MpCmdRun.exe`, else the one in Program Files.
fn mpcmdrun() -> Option<PathBuf> {
    let data = std::env::var_os("ProgramData").map(PathBuf::from)?.join("Microsoft/Windows Defender/Platform");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(data).into_iter().flatten().flatten().map(|e| e.path()).collect();
    versions.sort();
    let platform = versions.into_iter().rev().map(|d| d.join("MpCmdRun.exe")).find(|p| p.is_file());
    platform.or_else(|| std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join("Windows Defender/MpCmdRun.exe")).filter(|p| p.is_file()))
}

/// What MpCmdRun said. Exit code 0 is a clean scan; 2 is both "found something" and "could not scan", so the failure marker in its
/// text (the same in every Windows language) tells the two apart.
pub(crate) fn verdict(code: Option<i32>, out: &str) -> Res<ScanResult> {
    let failed = out.contains("CmdTool: Failed") || out.contains("[Failed]");
    match code {
        Some(0) if !failed => Ok(ScanResult { clean: true, detail: "Windows Defender found no threats in this file.".into() }),
        Some(2) if !failed => Ok(ScanResult { clean: false, detail: "Windows Defender reports a threat in this file. Do not use it.".into() }),
        _ => Err(invalid("Windows Defender could not scan this file. It may be switched off because another antivirus is in charge.")),
    }
}

/// All the program prints, read while it runs so that a long report cannot block it. Its text is in the code page of Windows, not
/// in UTF-8: the marks `verdict` looks for are plain letters, the rest may turn out garbled.
fn printed(mut out: impl std::io::Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut text = Vec::new();
        let _ = out.read_to_end(&mut text);
        String::from_utf8_lossy(&text).into_owned()
    })
}

/// A path as MpCmdRun wants it: absolute, without the `\\?\` prefix that `canonicalize` adds on Windows.
fn plain(p: &Path) -> String {
    let s = p.display().to_string();
    s.strip_prefix(r"\\?\").map_or(s.clone(), str::to_owned)
}

impl Backend {
    pub fn defender_scan(&self, raw: &str) -> Res<ScanResult> {
        let path = Path::new(raw.trim()).canonicalize().map_err(|_| invalid(format!("File not found: {raw}")))?;
        if !path.is_file() {
            return Err(invalid("Pick a file."));
        }
        let exe = mpcmdrun().filter(|_| cfg!(windows)).ok_or_else(|| invalid("Windows Defender was not found on this PC."))?;
        // No shell: the path is one argument, and an absolute path cannot be read as an option.
        let mut child = std::process::Command::new(exe)
            .args(["-Scan", "-ScanType", "3", "-DisableRemediation", "-File"])
            .arg(plain(&path))
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|_| invalid("Windows Defender could not be started."))?;
        let out = child.stdout.take().map(printed);
        let started = std::time::Instant::now();
        let status = loop {
            if let Some(s) = child.try_wait()? {
                break s;
            }
            if started.elapsed() > std::time::Duration::from_secs(600) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(invalid("The scan took too long and was stopped."));
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        };
        let out = out.and_then(|o| o.join().ok()).unwrap_or_default();
        verdict(status.code(), &out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scan_is_clean_threatening_or_failed() {
        assert!(verdict(Some(0), "Scanning x found no threats.").unwrap().clean);
        assert!(verdict(Some(0), "Skanowanie zakończone").unwrap().clean, "any language");
        assert!(!verdict(Some(2), "Scanning x found 1 threats.").unwrap().clean);
        assert!(!verdict(Some(2), "Skanowanie x: znaleziono zagrożenia").unwrap().clean, "any language");
        // what a PC with Defender switched off answers
        assert!(verdict(Some(2), "[Failed][0x80004005] Nieokreślony błąd.\nCmdTool: Failed with hr = 0x80004005").is_err());
        assert!(verdict(None, "garbage").is_err());
        // the same, as a Polish Windows prints it: code page 852, which is not UTF-8
        let text = printed(&b"Nieokre\x98lony b\x88\xa5d.\nCmdTool: Failed with hr = 0x80004005"[..]).join().unwrap();
        assert!(verdict(Some(2), &text).is_err(), "a scan that failed is not a threat");
    }

    #[test]
    fn the_verbatim_prefix_is_dropped() {
        assert_eq!(plain(Path::new(r"\\?\C:\a\b.zip")), r"C:\a\b.zip");
        assert_eq!(plain(Path::new(r"C:\a\b.zip")), r"C:\a\b.zip");
    }

}
