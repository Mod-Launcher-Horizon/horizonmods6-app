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
    #[error("unsafe path {0:?}")]
    Unsafe(String),
    /// Refused for safety for a reason that is not a bad path (a link, a zip bomb): the text is a whole sentence.
    #[error("{0}")]
    UnsafeContent(String),
    #[error("invalid: {0}")]
    Invalid(String),
    #[error("{what}: {}", hz_kernel::io_message(source))]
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
    #[error("HorizonMods is still putting mods in the game folder or taking them out. Wait until that is done, then try again.")]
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_cannot_be_changed_is_named_with_what_to_do_about_it() {
        let raw = if cfg!(windows) { 32 } else { 13 };
        let e = Err::<(), _>(std::io::Error::from_raw_os_error(raw)).ctx(|| "remove game/a.cfg".into()).unwrap_err();
        let text = hz_kernel::AppError::from(e).message;
        let want = if cfg!(windows) { "another program is using it (close it" } else { "access was denied" };
        assert!(text.starts_with("remove game/a.cfg: ") && text.contains(want) && !text.contains("os error"), "{text}");
        assert!(ApplyError::Busy.to_string().contains("try again"));
    }
}
