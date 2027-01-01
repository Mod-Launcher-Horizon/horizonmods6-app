//! Resumable, verified downloads. `fetch` handles one file; `Queue` runs many with a concurrency limit.
mod client;
mod fetch;
mod queue;

pub use client::{HttpClient, HttpResponse, ReqwestClient, not_secure};
pub use fetch::{Config, Control, Outcome, Spec, backoff_delay, fetch};
pub use queue::{Event, Queue, TransferId, TransferState, TransferStatus};

/// What a refused download means to the person waiting for it.
fn status_text(status: u16) -> String {
    match status {
        403 => "The download link has run out. Install it again: it goes on where it stopped.".into(),
        404 | 410 => "This version is no longer offered: its creator or HorizonMods withdrew it.".into(),
        s => format!("server answered {s}"),
    }
}

#[derive(Debug, thiserror::Error)]
pub enum WireError {
    /// Connection or body-read failure: worth retrying.
    #[error("The connection was lost. Check your internet connection, then try again: the download goes on where it stopped. ({0})")]
    Network(String),
    /// The certificate of the server was not accepted (see `not_secure`). The next try would end the same way.
    #[error("{0}")]
    NotSecure(&'static str),
    #[error("{}", status_text(*.0))]
    Status(u16),
    /// The server has too much to do and says when to come back.
    #[error("The server is busy right now. Try again in a minute: the download goes on where it stopped.")]
    Busy(std::time::Duration),
    #[error("problem with a file on this computer: {}", hz_kernel::io_message(.0))]
    Io(#[from] std::io::Error),
    #[error("The file that arrived is damaged, so it was not kept. Try again.")]
    HashMismatch,
    #[error("size mismatch: expected {expected}, got {actual}")]
    SizeMismatch { expected: u64, actual: u64 },
    #[error("invalid request: {0}")]
    Invalid(String),
    #[error("cancelled")]
    Cancelled,
}

impl WireError {
    pub(crate) fn retryable(&self) -> bool {
        match self {
            WireError::Network(_) | WireError::Busy(_) => true,
            WireError::Status(s) => *s == 408 || *s == 429 || *s >= 500,
            _ => false,
        }
    }
}

pub type Result<T> = std::result::Result<T, WireError>;

impl From<WireError> for hz_kernel::AppError {
    fn from(e: WireError) -> Self {
        use hz_kernel::ErrorCode as C;
        let code = match &e {
            WireError::Io(_) => C::Io,
            WireError::HashMismatch | WireError::SizeMismatch { .. } => C::Invalid,
            WireError::Invalid(_) => C::Invalid,
            WireError::Cancelled => C::Cancelled,
            WireError::Network(_) | WireError::NotSecure(_) | WireError::Status(_) | WireError::Busy(_) => C::Io,
        };
        Self::new(code, e.to_string())
    }
}
