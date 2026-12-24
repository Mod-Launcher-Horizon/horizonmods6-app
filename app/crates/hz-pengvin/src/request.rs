//! The launcher's request, and the events reported back to it.
use serde::Deserialize;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const API: u32 = 1;
const REQUEST_VAR: &str = "HORIZON_CORE_REQUEST";

#[derive(Debug, Deserialize)]
pub struct Request {
    pub game: Game,
    #[serde(default)]
    pub plugins: Vec<Plugin>,
    events: PathBuf,
}

#[derive(Debug, Deserialize)]
pub struct Game {
    pub dir: PathBuf,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Plugin {
    #[serde(rename = "mod")]
    pub mod_id: String,
    pub file: PathBuf,
}

impl Request {
    pub fn from_env() -> Result<Self, String> {
        let path = std::env::var_os(REQUEST_VAR).filter(|v| !v.is_empty()).ok_or_else(|| format!("{REQUEST_VAR} is not set"))?;
        let path = PathBuf::from(path);
        let text = std::fs::read(&path).map_err(|e| format!("the request {} cannot be read: {e}", path.display()))?;
        Self::parse(&text).map_err(|e| format!("the request {} is not understood: {e}", path.display()))
    }

    fn parse(text: &[u8]) -> Result<Self, String> {
        // the version first: a newer request may not have the fields this one needs
        let value: serde_json::Value = serde_json::from_slice(text).map_err(|e| e.to_string())?;
        if value["api"].as_u64() != Some(API.into()) {
            return Err(format!("the launcher speaks core API {}, this core speaks {API}", value["api"]));
        }
        serde_json::from_value(value).map_err(|e| e.to_string())
    }

    /// What is going on while the player waits for the game.
    pub fn status(&self, message: &str) {
        self.report(&serde_json::json!({ "event": "status", "message": message }));
    }

    /// Whether a plugin loaded, and if not, why.
    pub fn plugin(&self, mod_id: &str, result: &Result<(), String>) {
        let mut event = serde_json::json!({ "event": "plugin", "mod": mod_id, "ok": result.is_ok() });
        if let Err(why) = result {
            event["error"] = why.as_str().into();
        }
        self.report(&event);
    }

    /// The game is about to run, and which copy of it.
    pub fn started(&self, game: &Path) {
        self.report(&serde_json::json!({ "event": "started", "game": game }));
    }

    /// The game cannot be run. Shown to the player.
    pub fn error(&self, message: &str) {
        self.report(&serde_json::json!({ "event": "error", "message": message }));
    }

    /// The game must not fail because a report could not be written.
    fn report(&self, event: &serde_json::Value) {
        let written = std::fs::OpenOptions::new().create(true).append(true).open(&self.events).and_then(|mut f| f.write_all(format!("{event}\n").as_bytes()));
        if let Err(e) = written {
            eprintln!("horizon-core: {} cannot be written: {e}", self.events.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_fields_are_ignored_and_a_newer_request_is_refused_by_its_version() {
        let r = Request::parse(br#"{"api":1,"game":{"dir":"/g","exe":"/g/game.exe"},"plugins":[],"events":"/e","new":1}"#).unwrap();
        assert_eq!((r.game.dir.as_path(), r.events.as_path()), (Path::new("/g"), Path::new("/e")));
        assert!(Request::parse(br#"{"api":2,"title":{}}"#).unwrap_err().contains("core API 2"));
        assert!(Request::parse(br#"{"api":1}"#).is_err());
    }
}
