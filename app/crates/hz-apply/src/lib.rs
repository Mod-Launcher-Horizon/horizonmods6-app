//! Stage -> Plan -> Apply with a Ledger, so a game folder can always be returned to stock.
mod deploy;
mod fsops;
mod ledger;
mod lock;
mod plan;
mod safe;
mod stage;

use std::path::PathBuf;

pub use deploy::{ApplyReport, Deployer, Drift, DriftKind, Kept, LedgerState, Recovery, RunningProbe, Undone, adopt_moved, ledgers, reset_to_stock};
pub use fsops::{Fs, RealFs};
#[cfg(windows)]
pub use fsops::make_junction;
pub use ledger::{LEDGER_FILE, Record};
pub use plan::{Conflict, PlanMod, Plan, PlannedFile, plan, plan_in};
pub use safe::SafePath;
pub use stage::{Launch, Manifest, PlaceRule, StagedPack, stage, stage_exact};

#[derive(Debug, thiserror::Error)]
pub enum ApplyError {
    #[error("{0:?} leads out of the mod's own folder, or is a name Windows can't store")]
    Unsafe(String),
    /// Refused for safety for a reason that is not a bad path (a link, a zip bomb): the text is a whole sentence.
    #[error("{0}")]
    UnsafeContent(String),
    #[error("{0}")]
    Invalid(String),
    #[error("{what}: {source}")]
    Io {
        what: String,
        #[source]
        source: std::io::Error,
    },
    /// The game folder in the Ledger is not there; its record is kept for when it is back.
    #[error("the game folder {} is not there", .0.display())]
    GameMissing(PathBuf),
    #[error("the game is running")]
    GameRunning,
    #[error("another apply is in progress")]
    Busy,
    #[error("cancelled")]
    Cancelled,
    #[error("ledger is corrupt: {0}")]
    LedgerCorrupt(String),
    #[error("{0}")]
    Dependency(String),
}

pub type Result<T> = std::result::Result<T, ApplyError>;

pub(crate) trait IoContext<T> {
    fn ctx(self, what: impl FnOnce() -> String) -> Result<T>;
}

impl<T> IoContext<T> for std::io::Result<T> {
    fn ctx(self, what: impl FnOnce() -> String) -> Result<T> {
        self.map_err(|source| ApplyError::Io { what: what(), source })
    }
}

impl From<ApplyError> for hz_kernel::AppError {
    fn from(e: ApplyError) -> Self {
        use hz_kernel::ErrorCode as C;
        let code = match &e {
            ApplyError::Unsafe(_) | ApplyError::UnsafeContent(_) => C::Unsafe,
            ApplyError::Invalid(_) | ApplyError::LedgerCorrupt(_) => C::Invalid,
            ApplyError::Io { .. } | ApplyError::GameMissing(_) => C::Io,
            ApplyError::Cancelled => C::Cancelled,
            ApplyError::Dependency(_) => C::Cycle,
            ApplyError::GameRunning | ApplyError::Busy => C::Internal,
        };
        Self::new(code, e.to_string())
    }
}
