//! Resumable, verified downloads. `fetch` handles one file; `Queue` runs many with a concurrency limit.
mod client;
mod fetch;
mod queue;

pub use client::{HttpClient, HttpResponse, ReqwestClient};
pub use fetch::{Config, Control, Outcome, Spec, backoff_delay, fetch};
pub use queue::{Event, Queue, TransferId, TransferState, TransferStatus};

#[derive(Debug, thiserror::Error)]
pub enum WireError {
    /// Connection or body-read failure: worth retrying.
    #[error("network: {0}")]
    Network(String),
    #[error("server answered {0}")]
    Status(u16),
    #[error("local io: {0}")]
    Io(#[from] std::io::Error),
    #[error("sha-256 mismatch")]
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
            WireError::Network(_) => true,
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
            WireError::Network(_) | WireError::Status(_) => C::Io,
        };
        Self::new(code, e.to_string())
    }
}
