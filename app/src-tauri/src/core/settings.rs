//! App settings, stored as one JSON value in the vault.
use super::dto::{Settings, SettingsPatch, StoredSettings};
use super::{Backend, Res};

const KEY: &str = "settings";

impl Backend {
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
