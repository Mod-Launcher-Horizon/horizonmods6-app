//! Finds game installs, identifies their build and plans a launch. All system access goes through traits.
pub mod detect;
pub mod epic;
pub mod exe;
pub mod icon;
pub mod launch;
pub mod probe;
pub mod process;
pub mod publisher;
pub mod spec;
pub mod steam;
pub mod vdf;

pub use exe::{ExeIdentity, identify_exe};
pub use icon::exe_icon_png;
pub use launch::LaunchPlan;
pub use probe::{Probe, SystemProbe};
pub use process::{ProcessList, is_game_running};
pub use spec::{GameInstall, GameSpec, Store};

/// Runs every store finder and returns installs de-duplicated by root folder.
pub fn find_installs(probe: &dyn Probe, spec: &GameSpec) -> Vec<GameInstall> {
    let mut all = steam::find(probe, spec);
    all.extend(epic::find(probe, spec));
    all.extend(publisher::find(probe, spec));
    let mut seen = std::collections::BTreeSet::new();
    all.retain(|i| seen.insert(i.root.clone()));
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::fake::FakeProbe;

    #[test]
    fn aggregates_and_dedupes() {
        let spec = GameSpec { publisher_registry_key: r"SOFTWARE\R".into(), epic_app_name: "E".into(), exe_name: "G.exe".into(), ..GameSpec::default() };
        let m = "/pd/Epic/EpicGamesLauncher/Data/Manifests/a.item";
        let p = FakeProbe::default()
            .env("ProgramData", "/pd")
            .file(m, r#"{"AppName":"E","InstallLocation":"/same"}"#)
            .reg(r"HKLM\SOFTWARE\R", "InstallFolder", "/same")
            .file("/same/G.exe", "");
        let r = find_installs(&p, &spec);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].store, Store::Epic);
    }
}
