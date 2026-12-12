use crate::probe::Probe;
use crate::spec::{GameInstall, GameSpec, Store};
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Item {
    app_name: String,
    install_location: String,
}

pub fn find(probe: &dyn Probe, spec: &GameSpec) -> Vec<GameInstall> {
    let data = probe.env_var("ProgramData").unwrap_or_else(|| r"C:\ProgramData".into());
    let dir = Path::new(&data).join("Epic/EpicGamesLauncher/Data/Manifests");
    let Ok(entries) = probe.list_dir(&dir) else { return Vec::new() };
    entries
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "item"))
        .filter_map(|p| serde_json::from_str::<Item>(&probe.read_text(&p).ok()?).ok())
        .filter(|i| i.app_name == spec.epic_app_name)
        .filter_map(|i| {
            let root = PathBuf::from(i.install_location);
            let exe = root.join(&spec.exe_name);
            probe.is_file(&exe).then_some(GameInstall { store: Store::Epic, root, exe })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::fake::FakeProbe;

    #[test]
    fn matches_app_name_and_skips_garbage() {
        let m = "/pd/Epic/EpicGamesLauncher/Data/Manifests";
        let p = FakeProbe::default()
            .env("ProgramData", "/pd")
            .file(&format!("{m}/a.item"), r#"{"AppName":"Wanted","InstallLocation":"/games/g","Other":1}"#)
            .file(&format!("{m}/b.item"), r#"{"AppName":"Else","InstallLocation":"/games/x"}"#)
            .file(&format!("{m}/c.item"), "not json")
            .file(&format!("{m}/d.txt"), r#"{"AppName":"Wanted","InstallLocation":"/games/y"}"#)
            .file("/games/g/Game.exe", "")
            .file("/games/x/Game.exe", "");
        let spec = GameSpec { epic_app_name: "Wanted".into(), exe_name: "Game.exe".into(), ..GameSpec::default() };
        let r = find(&p, &spec);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].root, Path::new("/games/g"));
    }
}
