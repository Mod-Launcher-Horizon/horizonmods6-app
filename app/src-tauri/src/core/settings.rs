//! App settings, stored as one JSON value in the vault.
use super::dto::{Settings, SettingsPatch, StoredSettings};
use super::{Backend, Res};

const KEY: &str = "settings";

/// The setup program leaves `setup.json` next to the app when the person asked to choose a mod loader.
/// It is read once: asking again returns false.
fn take_setup_flag(dir: &std::path::Path) -> bool {
    let file = dir.join("setup.json");
    let wanted = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()).is_some_and(|v| v["loader"] == true);
    if wanted {
        let _ = std::fs::remove_file(&file);
    }
    wanted
}

impl Backend {
    /// True once after a setup that ticked "choose a mod loader".
    pub fn system_loader_wanted(&self) -> bool {
        std::env::current_exe().ok().and_then(|e| e.parent().map(take_setup_flag)).unwrap_or(false)
    }

    pub(crate) fn stored_settings(&self) -> StoredSettings {
        self.kv_json(KEY).unwrap_or_default()
    }

    pub fn settings_get(&self) -> Settings {
        Settings { data_dir: self.dirs.root.display().to_string(), stored: self.stored_settings() }
    }

    /// `dataDir` is not part of the patch type, so it cannot be changed from the UI.
    pub fn settings_update(&self, p: SettingsPatch) -> Res<Settings> {
        let mut s = self.stored_settings();
        s.deploy = p.deploy.unwrap_or(s.deploy);
        s.channel = p.channel.unwrap_or(s.channel);
        s.telemetry = p.telemetry.unwrap_or(s.telemetry);
        s.crash_reports = p.crash_reports.unwrap_or(s.crash_reports);
        s.nsfw = p.nsfw.unwrap_or(s.nsfw);
        s.streamer_mode = p.streamer_mode.unwrap_or(s.streamer_mode);
        s.update_policy = p.update_policy.unwrap_or(s.update_policy);
        s.onboarded = p.onboarded.unwrap_or(s.onboarded);
        self.set_kv_json(KEY, &s)?;
        Ok(self.settings_get())
    }
}

#[cfg(test)]
mod setup_flag_tests {
    use super::take_setup_flag;

    #[test]
    fn the_setup_flag_is_taken_once_and_only_when_asked_for() {
        let d = tempfile::tempdir().unwrap();
        assert!(!take_setup_flag(d.path()));
        std::fs::write(d.path().join("setup.json"), r#"{"loader":false}"#).unwrap();
        assert!(!take_setup_flag(d.path()));
        std::fs::write(d.path().join("setup.json"), r#"{"loader":true}"#).unwrap();
        assert!(take_setup_flag(d.path()));
        assert!(!take_setup_flag(d.path()), "read once");
        std::fs::write(d.path().join("setup.json"), "not json").unwrap();
        assert!(!take_setup_flag(d.path()));
    }
}
