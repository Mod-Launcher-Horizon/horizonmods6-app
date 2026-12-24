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
    // Windows: 32 and 33 are a sharing or lock violation, 5 is access denied, 112 and 39 are a full disk. The same numbers mean
    // other things elsewhere, where the kind says enough.
    let what = match (e.raw_os_error().filter(|_| cfg!(windows)), e.kind()) {
        (Some(32 | 33), _) => "another program is using it (close it, or a window open in that folder, and try again)",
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
        _ => "an operating system error",
    };
    match e.raw_os_error() {
        Some(n) => format!("{what} (error {n})"),
        None => what.to_owned(),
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
        }
        // 39 is a full disk on Windows
        #[cfg(target_os = "linux")]
        for (n, text) in [(39, "the folder is not empty (error 39)"), (28, "the disk is full (error 28)"), (30, "the disk or folder is read-only (error 30)"), (5, "an operating system error (error 5)")] {
            assert_eq!(io_message(&std::io::Error::from_raw_os_error(n)), text);
        }
        assert_eq!(io_message(&std::io::Error::from(std::io::ErrorKind::PermissionDenied)), "access was denied");
    }

    #[test]
    fn io_not_found_maps() {
        let e: AppError = std::io::Error::from(std::io::ErrorKind::NotFound).into();
        assert_eq!(e.code, ErrorCode::NotFound);
    }
}
