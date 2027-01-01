use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// Stable machine-readable error categories; the UI maps these to texts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    Invalid,
    NotFound,
    Io,
    Unsafe,
    LimitExceeded,
    Signature,
    Cancelled,
    Unsupported,
    Dependency,
    Clash,
    Cycle,
    Internal,
}

/// The error type that crosses crate and IPC boundaries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppError {
    pub code: ErrorCode,
    pub message: String,
    pub context: BTreeMap<String, String>,
}

impl AppError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), context: BTreeMap::new() }
    }

    pub fn with(mut self, key: &str, value: impl ToString) -> Self {
        self.context.insert(key.to_owned(), value.to_string());
        self
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.code, self.message)
    }
}

impl std::error::Error for AppError {}

/// A file-system error in English. `io::Error`'s own text comes from the operating system in the person's language (on a Polish
/// Windows: "Proces nie może uzyskać dostępu do pliku..."), but the app is English only.
pub fn io_message(e: &std::io::Error) -> String {
    use std::io::ErrorKind::*;
    // Windows: 32 and 33 are a sharing or lock violation, 5 is access denied, 225 and 226 are a file the virus scanner does not let
    // through, 112 and 39 are a full disk. The same numbers mean other things elsewhere, where the kind says enough.
    let what = match (e.raw_os_error().filter(|_| cfg!(windows)), e.kind()) {
        (Some(32 | 33), _) => "another program is using it (close it, or a window open in that folder, and try again)",
        (Some(225 | 226), _) => "a security program on this PC blocked it",
        // a program that Windows does not start: 740 wants an administrator, 193 and 216 are no program for this PC (or half a
        // file), 1260 and 4551 are switched off by a rule of the PC or by Smart App Control
        (Some(740), _) => "it asks to be run as administrator. Switch that off in the file's Properties, under Compatibility, or start HorizonMods as administrator",
        (Some(193 | 216), _) => "the file is damaged, or was made for another kind of PC. Install or repair it again",
        (Some(1260 | 4551), _) => "a rule of this PC (Smart App Control, or whoever manages the PC) does not allow that program",
        // a drive that was pulled out or is failing, and a shared folder that is out of reach
        (Some(21 | 433 | 1006 | 1117 | 1167), _) => "the drive it is on does not answer. Check that it is connected",
        (Some(53 | 59 | 64 | 67), _) => "the network folder it is on can't be reached. Check the connection",
        (Some(5), _) | (_, PermissionDenied) => "access was denied",
        (Some(112 | 39), _) | (_, StorageFull) => "the disk is full",
        (_, NotFound) => "it was not found",
        (_, AlreadyExists) => "it already exists",
        (_, ReadOnlyFilesystem) => "the disk or folder is read-only",
        (_, DirectoryNotEmpty) => "the folder is not empty",
        (_, ExecutableFileBusy) => "the program is running (close it and try again)",
        (_, InvalidFilename) => "the name is too long or not allowed there",
        (_, TimedOut) => "it timed out",
        (_, InvalidInput | InvalidData) => "the data was not valid",
        // the cloud's own numbers: its program is not running (362, 404), no network (388), or it failed or took too long (389, 426)
        (Some(362 | 388 | 389 | 404 | 426), _) => "its content is still in the cloud (OneDrive or the like) and could not be downloaded: start that program, check the connection, and try again",
        (Some(395), _) => "the cloud program (OneDrive or the like) does not give access to it",
        (_, FileTooLarge) => "the file is too large for that disk (one formatted as FAT32 takes files of up to 4 GB)",
        _ => "an operating system error",
    };
    match e.raw_os_error() {
        Some(n) => format!("{what} (error {n})"),
        None => what.to_owned(),
    }
}

/// Does something to a file that was just written, again for a few seconds while Windows says another program has it: virus
/// scanners and the search index open every new file for a moment, and let go by themselves.
pub fn when_free<T>(mut act: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match act() {
            // 5 is also what a folder says when a file inside it is open
            Err(e) if cfg!(windows) && matches!(e.raw_os_error(), Some(5 | 32 | 33)) && std::time::Instant::now() < until => std::thread::sleep(std::time::Duration::from_millis(50)),
            done => return done,
        }
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        let code = if e.kind() == std::io::ErrorKind::NotFound { ErrorCode::NotFound } else { ErrorCode::Io };
        Self::new(code, io_message(&e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_and_serde() {
        let e = AppError::new(ErrorCode::Unsafe, "bad path").with("path", "../x");
        let json = serde_json::to_string(&e).unwrap();
        assert!(json.contains("\"unsafe\""));
        assert_eq!(e.context["path"], "../x");
    }

    #[test]
    fn file_system_errors_are_english_whatever_the_system_language() {
        #[cfg(windows)]
        {
            let busy = std::io::Error::from_raw_os_error(32);
            assert_eq!(io_message(&busy), "another program is using it (close it, or a window open in that folder, and try again) (error 32)");
            assert!(AppError::from(busy).message.starts_with("another program is using it"));
            for (n, text) in [(362, "its content is still in the cloud"), (388, "its content is still in the cloud"), (404, "its content is still in the cloud"), (395, "the cloud program"), (223, "the file is too large for that disk")] {
                let said = io_message(&std::io::Error::from_raw_os_error(n));
                assert!(said.starts_with(text) && said.ends_with(&format!("(error {n})")), "{said}");
            }
            assert_eq!(io_message(&std::io::Error::from_raw_os_error(225)), "a security program on this PC blocked it (error 225)");
        }
        // 39 is a full disk on Windows
        #[cfg(target_os = "linux")]
        for (n, text) in [(39, "the folder is not empty (error 39)"), (28, "the disk is full (error 28)"), (30, "the disk or folder is read-only (error 30)"), (27, "the file is too large for that disk (one formatted as FAT32 takes files of up to 4 GB) (error 27)"), (5, "an operating system error (error 5)")] {
            assert_eq!(io_message(&std::io::Error::from_raw_os_error(n)), text);
        }
        assert_eq!(io_message(&std::io::Error::from(std::io::ErrorKind::PermissionDenied)), "access was denied");
    }

    /// A game that does not start, or a drive that was pulled out: the message says what to do, not only a number.
    #[test]
    #[cfg(windows)]
    fn a_program_that_windows_does_not_start_is_told_with_what_to_do() {
        let file = std::env::temp_dir().join(format!("hz-kernel-half-a-program-{}.exe", std::process::id()));
        std::fs::write(&file, b"MZ").unwrap();
        let e = std::process::Command::new(&file).spawn().unwrap_err();
        std::fs::remove_file(&file).unwrap();
        assert!(io_message(&e).starts_with("the file is damaged, or was made for another kind of PC"), "{}", io_message(&e));
        for (numbers, text) in [
            (&[740][..], "it asks to be run as administrator"),
            (&[193, 216], "the file is damaged"),
            (&[1260, 4551], "a rule of this PC"),
            (&[21, 433, 1006, 1117, 1167], "the drive it is on does not answer"),
            (&[53, 59, 64, 67], "the network folder it is on can't be reached"),
        ] {
            for n in numbers {
                let said = io_message(&std::io::Error::from_raw_os_error(*n));
                assert!(said.starts_with(text) && said.ends_with(&format!("(error {n})")), "{said}");
            }
        }
    }

    #[test]
    fn io_not_found_maps() {
        let e: AppError = std::io::Error::from(std::io::ErrorKind::NotFound).into();
        assert_eq!(e.code, ErrorCode::NotFound);
    }
}
