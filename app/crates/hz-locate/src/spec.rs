use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// What to look for. The real identifiers are not known yet, so the defaults are placeholders
/// that match nothing real; production values come from configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameSpec {
    pub steam_app_id: String,
    pub epic_app_name: String,
    pub exe_name: String,
    /// Registry key (under HKLM) holding `InstallFolder` for the publisher's launcher.
    pub publisher_registry_key: String,
}

impl Default for GameSpec {
    fn default() -> Self {
        Self {
            steam_app_id: "0".into(),
            epic_app_name: "PLACEHOLDER".into(),
            exe_name: "game_scarlett_master.exe".into(),
            publisher_registry_key: r"SOFTWARE\WOW6432Node\PLACEHOLDER".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Store {
    Steam,
    Epic,
    Publisher,
    /// Chosen by the player with the folder picker.
    Manual,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameInstall {
    pub store: Store,
    pub root: PathBuf,
    pub exe: PathBuf,
}
