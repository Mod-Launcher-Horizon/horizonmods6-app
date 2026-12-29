//! SQLite persistence: games, installed mods, loadouts, transfers, settings, notices.
mod migrations;
mod model;
mod repo;
mod secret;
pub use secret::SealKey;

pub use model::*;

use rusqlite::Connection;
use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    #[error("database: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("already exists: {0}")]
    Conflict(String),
    #[error("invalid: {0}")]
    Invalid(String),
    #[error("database schema v{found} is newer than this build (v{supported})")]
    TooNew { found: u32, supported: u32 },
}

impl VaultError {
    /// The database could not be read just now (locked, no rights, a full or failing disk): that says nothing about what is in it.
    pub fn is_out_of_reach(&self) -> bool {
        use rusqlite::ErrorCode as E;
        matches!(self, Self::Sqlite(rusqlite::Error::SqliteFailure(f, _)) if matches!(f.code, E::DatabaseBusy | E::DatabaseLocked | E::CannotOpen | E::PermissionDenied | E::ReadOnly | E::SystemIoFailure | E::DiskFull | E::OutOfMemory))
    }
}

pub type Result<T> = std::result::Result<T, VaultError>;

pub struct Vault {
    conn: Connection,
}

impl Vault {
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    /// Writes a complete copy to `to`, without the settings named in `leave_out` (a sign-in token has no place in a copy).
    pub fn copy_to(&self, to: &Path, leave_out: &[&str]) -> Result<()> {
        let part = to.with_extension("part");
        let _ = std::fs::remove_file(&part);
        self.conn.execute("VACUUM INTO ?1", [part.to_string_lossy()])?;
        let copy = Connection::open(&part)?;
        for key in leave_out {
            copy.execute("DELETE FROM settings WHERE key = ?1", [key])?;
        }
        copy.execute_batch("VACUUM")?; // what was deleted is not left in free pages
        drop(copy);
        std::fs::rename(&part, to).map_err(|e| VaultError::Invalid(e.to_string()))
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", true)?;
        // WAL is a no-op for in-memory databases, which is fine.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        migrations::run(&conn)?;
        Ok(Self { conn })
    }

    pub fn schema_version(&self) -> Result<u32> {
        Ok(self.conn.pragma_query_value(None, "user_version", |r| r.get(0))?)
    }
}

impl From<VaultError> for hz_kernel::AppError {
    fn from(e: VaultError) -> Self {
        use hz_kernel::ErrorCode as C;
        let code = match &e {
            VaultError::NotFound(_) => C::NotFound,
            VaultError::Conflict(_) | VaultError::Invalid(_) | VaultError::Json(_) => C::Invalid,
            VaultError::Sqlite(_) => C::Io,
            VaultError::TooNew { .. } => C::Unsupported,
        };
        Self::new(code, e.to_string())
    }
}
