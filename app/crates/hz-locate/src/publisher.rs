use crate::probe::Probe;
use crate::spec::{GameInstall, GameSpec, Store};
use std::path::PathBuf;

pub fn find(probe: &dyn Probe, spec: &GameSpec) -> Vec<GameInstall> {
    let key = format!(r"HKLM\{}", spec.publisher_registry_key);
    let Some(folder) = probe.registry_string(&key, "InstallFolder") else { return Vec::new() };
    let root = PathBuf::from(folder);
    let exe = root.join(&spec.exe_name);
    if probe.is_file(&exe) { vec![GameInstall { store: Store::Publisher, root, exe }] } else { Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::fake::FakeProbe;

    #[test]
    fn reads_install_folder() {
        let spec = GameSpec { publisher_registry_key: r"SOFTWARE\R\G".into(), exe_name: "G.exe".into(), ..GameSpec::default() };
        let p = FakeProbe::default().reg(r"HKLM\SOFTWARE\R\G", "InstallFolder", "/rs/g").file("/rs/g/G.exe", "");
        assert_eq!(find(&p, &spec).len(), 1);
        assert!(find(&FakeProbe::default(), &spec).is_empty());
    }
}
