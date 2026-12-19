use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Game {
    pub id: i64,
    pub root: String,
    pub store: String,
    pub build: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Local,
    Platform,
}

impl Source {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Source::Local => "local",
            Source::Platform => "platform",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledMod {
    pub ident: String,
    pub rev: String,
    pub source: Source,
    pub size: u64,
    pub installed_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Loadout {
    pub id: i64,
    pub game_id: i64,
    pub name: String,
}

/// Position is implied by the order of the entries in a loadout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub ident: String,
    pub enabled: bool,
    pub pinned_rev: Option<String>,
    pub tunables: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TransferState {
    Queued,
    Running,
    Paused,
    Done,
    Failed,
    Cancelled,
}

impl TransferState {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            TransferState::Queued => "queued",
            TransferState::Running => "running",
            TransferState::Paused => "paused",
            TransferState::Done => "done",
            TransferState::Failed => "failed",
            TransferState::Cancelled => "cancelled",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transfer {
    pub id: i64,
    pub url: String,
    pub dest: String,
    pub ident: Option<String>,
    pub state: TransferState,
    pub bytes_done: u64,
    pub bytes_total: Option<u64>,
    pub error: Option<String>,
    pub created_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notice {
    pub id: i64,
    pub kind: String,
    pub body: String,
    pub created_at: i64,
    pub read: bool,
}

pub const LOADOUT_FORMAT: &str = "hz-loadout";
pub const LOADOUT_VERSION: u32 = 1;

/// Portable loadout file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoadoutFile {
    pub format: String,
    pub version: u32,
    pub name: String,
    pub entries: Vec<Entry>,
}
