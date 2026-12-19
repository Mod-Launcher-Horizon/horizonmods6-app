use crate::probe::Probe;
use crate::spec::{GameInstall, GameSpec, Store};
use crate::vdf::{self, Kv};
use hz_pack::SafePath;
use std::path::{Path, PathBuf};

fn steam_root(probe: &dyn Probe) -> Option<PathBuf> {
    probe.registry_string(r"HKCU\Software\Valve\Steam", "SteamPath").map(PathBuf::from).or_else(|| {
        if let Some(p) = probe.env_var("ProgramFiles(x86)") {
            return Some(Path::new(&p).join("Steam"));
        }
        // Linux: the usual places of a native and a Flatpak Steam; the one that holds a library list wins
        let home = PathBuf::from(probe.env_var("HOME")?);
        [".local/share/Steam", ".steam/steam", ".steam/root", ".var/app/com.valvesoftware.Steam/.local/share/Steam"]
            .iter()
            .map(|d| home.join(d))
            .find(|r| probe.is_file(&r.join("steamapps/libraryfolders.vdf")))
    })
}

fn libraries(probe: &dyn Probe, root: &Path) -> Vec<PathBuf> {
    let mut libs = vec![root.to_path_buf()];
    let parsed = probe.read_text(&root.join("steamapps/libraryfolders.vdf")).ok().and_then(|t| vdf::parse(&t).ok());
    if let Some(folders) = parsed.as_ref().and_then(|kv| kv.get("libraryfolders")) {
        for (_, entry) in folders.entries() {
            // Old files store the path directly as the value; newer ones nest it under "path".
            let path = entry.as_str().or_else(|| entry.get("path").and_then(Kv::as_str));
            if let Some(p) = path.map(PathBuf::from).filter(|p| !libs.contains(p)) {
                libs.push(p);
            }
        }
    }
    libs
}

pub fn find(probe: &dyn Probe, spec: &GameSpec) -> Vec<GameInstall> {
    // The id is interpolated into a file name, so it must be digits only.
    if spec.steam_app_id.is_empty() || !spec.steam_app_id.bytes().all(|b| b.is_ascii_digit()) {
        return Vec::new();
    }
    let Some(root) = steam_root(probe) else { return Vec::new() };
    let mut found = Vec::new();
    for lib in libraries(probe, &root) {
        let apps = lib.join("steamapps");
        let manifest = apps.join(format!("appmanifest_{}.acf", spec.steam_app_id));
        let Some(dir) = probe.read_text(&manifest).ok().and_then(|t| vdf::parse(&t).ok()).and_then(|kv| {
            kv.get("AppState")?.get("installdir")?.as_str().map(str::to_owned)
        }) else {
            continue;
        };
        // installdir is attacker-influenced text: keep it a single plain segment.
        if dir.contains('/') || SafePath::parse(&dir).is_err() {
            continue;
        }
        let game_root = apps.join("common").join(dir);
        let exe = game_root.join(&spec.exe_name);
        if probe.is_file(&exe) {
            found.push(GameInstall { store: Store::Steam, root: game_root, exe });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::fake::FakeProbe;

    fn spec() -> GameSpec {
        GameSpec { steam_app_id: "123".into(), exe_name: "Game.exe".into(), ..GameSpec::default() }
    }

    #[test]
    fn finds_install_in_secondary_library() {
        let p = FakeProbe::default()
            .reg(r"HKCU\Software\Valve\Steam", "SteamPath", "/steam")
            .file("/steam/steamapps/libraryfolders.vdf", "\"libraryfolders\" { \"0\" { \"path\" \"/steam\" } \"1\" { \"path\" \"/lib2\" } }")
            .file("/lib2/steamapps/appmanifest_123.acf", "\"AppState\" { \"appid\" \"123\" \"installdir\" \"Grand Game\" }")
            .file("/lib2/steamapps/common/Grand Game/Game.exe", "");
        let r = find(&p, &spec());
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].root, Path::new("/lib2/steamapps/common/Grand Game"));
    }

    #[test]
    fn finds_the_game_in_a_linux_steam_folder_and_prefers_the_one_that_exists() {
        let p = FakeProbe::default()
            .env("HOME", "/home/me")
            .file("/home/me/.steam/steam/steamapps/libraryfolders.vdf", "\"libraryfolders\" { \"0\" { \"path\" \"/home/me/.steam/steam\" } }")
            .file("/home/me/.steam/steam/steamapps/appmanifest_123.acf", "\"AppState\" { \"installdir\" \"Grand Game\" }")
            .file("/home/me/.steam/steam/steamapps/common/Grand Game/Game.exe", "");
        assert_eq!(find(&p, &spec()).len(), 1);
        assert!(find(&FakeProbe::default().env("HOME", "/home/me"), &spec()).is_empty());
    }

    #[test]
    fn rejects_hostile_installdir_bad_id_and_missing_exe() {
        let base = FakeProbe::default().reg(r"HKCU\Software\Valve\Steam", "SteamPath", "/steam");
        let hostile = base
            .file("/steam/steamapps/appmanifest_123.acf", "\"AppState\" { \"installdir\" \"..\" }")
            .file("/steam/steamapps/common/../Game.exe", "");
        assert!(find(&hostile, &spec()).is_empty());
        let no_exe = FakeProbe::default()
            .reg(r"HKCU\Software\Valve\Steam", "SteamPath", "/steam")
            .file("/steam/steamapps/appmanifest_123.acf", "\"AppState\" { \"installdir\" \"G\" }");
        assert!(find(&no_exe, &spec()).is_empty());
        let bad_id = GameSpec { steam_app_id: "1/../2".into(), ..spec() };
        assert!(find(&no_exe, &bad_id).is_empty());
    }
}
