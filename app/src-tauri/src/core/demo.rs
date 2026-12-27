//! Placeholder mods so a fresh install can show what the Garage looks like. They hold one text file and touch no game files.
use super::{Backend, Res};
use crate::error::invalid;

const DEMOS: [(&str, &str, &str); 8] = [
    ("demo/gulf-coast-dusk", "Gulf Coast Dusk", "Warm evening light over the coast."),
    ("demo/low-tide-traffic", "Low Tide Traffic", "Quieter roads near the water."),
    ("demo/salt-and-chrome", "Salt & Chrome Pack", "Weathered chrome for harbour vehicles."),
    ("demo/everglade-ambience", "Everglade Ambience", "Insects, frogs and distant thunder."),
    ("demo/neon-pavement", "Neon Pavement", "Wet-street reflections after dark."),
    ("demo/dockside-radio", "Dockside Radio", "A placeholder radio station."),
    ("demo/harbor-lights", "Harbor Lights", "Brighter, bluer marina lighting."),
    ("demo/cruise-control", "Cruise Control+", "Placeholder driving tweaks."),
];

impl Backend {
    /// Installs the placeholder mods that are not installed yet. Returns how many were added.
    pub fn demo_seed(&self) -> Res<u32> {
        if !cfg!(debug_assertions) {
            return Err(crate::error::invalid("Sample mods exist only in development builds."));
        }
        let have: Vec<String> = self.library_list()?.into_iter().map(|m| m.ident).collect();
        let work = self.dirs.builds.join("demo");
        let mut added = 0;
        for (ident, title, blurb) in DEMOS {
            if have.iter().any(|h| h == ident) { continue }
            let dir = work.join(ident.replace('/', "_"));
            std::fs::create_dir_all(&dir)?;
            std::fs::write(dir.join("README.txt"), format!("{title}\nPlaceholder content for the HorizonMods demo.\n"))?;
            let manifest = serde_json::json!({
                "ident": ident, "title": title, "rev": "1.0.0", "blurb": format!("{blurb} By demo."),
                "credits": [{"who": "demo", "role": "author"}], "licence": "MIT", "class": "asset",
                "target": {"game": "horizon", "builds": ["1.0"]}, "needs": [],
                "place": [{"src": "README.txt", "dest": null}],
            });
            std::fs::write(dir.join("pack.json"), manifest.to_string())?;
            let bytes = hz_pack::build::build_pack(&dir).map_err(|e| invalid(e.to_string()))?;
            let pack = work.join(format!("{}.hzpack", ident.replace('/', "_")));
            std::fs::write(&pack, bytes)?;
            self.library_install_from_file(&pack.display().to_string())?;
            added += 1;
        }
        let _ = std::fs::remove_dir_all(work);
        Ok(added)
    }
}
