//! Loadouts: named sets of enabled mods, their order and options, per game.
use super::dto::Loadout;
use super::paths::{existing_file, new_file, write_atomic};
use super::time::iso_utc;
use super::{Backend, Res};
use crate::error::{invalid, not_found};
use hz_vault::VaultError;
use serde_json::Value;

const MAX_LOADOUT_FILE: u64 = 1024 * 1024;
const PLACEHOLDER_GAME: &str = "(no game)";

fn name_taken(e: VaultError) -> hz_kernel::AppError {
    match e {
        VaultError::Conflict(_) => invalid("A loadout with that name already exists."),
        e => e.into(),
    }
}

impl Backend {
    /// The vault row loadouts hang off: the active install, or a stand-in so the library works before a game is found.
    pub(crate) fn game_row_id(&self) -> Res<i64> {
        if let Ok(i) = self.active_install() {
            return Ok(i.vault_id);
        }
        let v = self.vault();
        Ok(match v.games()?.into_iter().find(|g| g.root == PLACEHOLDER_GAME) {
            Some(g) => g.id,
            None => v.add_game(PLACEHOLDER_GAME, "none", None)?.id,
        })
    }

    pub(crate) fn active_loadout(&self) -> Res<hz_vault::Loadout> {
        let gid = self.game_row_id()?;
        let key = format!("loadout.active.{gid}");
        let all = self.vault().loadouts(gid)?;
        let wanted = self.kv(&key).and_then(|s| s.parse::<i64>().ok());
        if let Some(l) = all.iter().find(|l| Some(l.id) == wanted).or(all.first()) {
            if Some(l.id) != wanted {
                self.set_kv(&key, &l.id.to_string())?;
            }
            return Ok(l.clone());
        }
        let l = self.vault().create_loadout(gid, "Default")?;
        self.set_kv(&key, &l.id.to_string())?;
        Ok(l)
    }

    pub(crate) fn touch_loadout(&self, id: i64) -> Res<()> {
        self.set_kv(&format!("loadout.updated.{id}"), &self.now().to_string())
    }

    fn loadout_dto(&self, l: &hz_vault::Loadout, active: i64) -> Res<Loadout> {
        let updated = self.kv(&format!("loadout.updated.{}", l.id)).and_then(|s| s.parse().ok()).unwrap_or_else(|| self.now());
        let enabled_count = self.vault().entries(l.id)?.iter().filter(|e| e.enabled).count();
        Ok(Loadout { id: l.id.to_string(), name: l.name.clone(), active: l.id == active, enabled_count, updated_at: iso_utc(updated) })
    }

    fn loadout_by_id(&self, id: &str) -> Res<hz_vault::Loadout> {
        let id: i64 = id.parse().map_err(|_| not_found("No such loadout."))?;
        let l = self.vault().loadout(id).map_err(|_| not_found("No such loadout."))?;
        // Never touch another game's loadouts.
        if l.game_id != self.game_row_id()? {
            return Err(not_found("No such loadout."));
        }
        Ok(l)
    }

    pub fn loadouts_list(&self) -> Res<Vec<Loadout>> {
        let active = self.active_loadout()?.id;
        self.active_entries()?;
        let gid = self.game_row_id()?;
        let all = self.vault().loadouts(gid)?;
        all.iter().map(|l| self.loadout_dto(l, active)).collect()
    }

    pub fn loadouts_create(&self, name: &str) -> Res<Loadout> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 60 {
            return Err(invalid("Give the loadout a name (up to 60 characters)."));
        }
        let gid = self.game_row_id()?;
        let l = self.vault().create_loadout(gid, name).map_err(name_taken)?;
        self.touch_loadout(l.id)?;
        self.loadout_dto(&l, self.active_loadout()?.id)
    }

    pub fn loadouts_duplicate(&self, id: &str) -> Res<Loadout> {
        let src = self.loadout_by_id(id)?;
        let copy = (1..50)
            .find_map(|n| {
                let name = if n == 1 { format!("{} copy", src.name) } else { format!("{} copy {n}", src.name) };
                match self.vault().duplicate_loadout(src.id, &name) {
                    Err(VaultError::Conflict(_)) => None,
                    other => Some(other),
                }
            })
            .ok_or_else(|| invalid("Too many copies of this loadout already."))??;
        self.touch_loadout(copy.id)?;
        self.loadout_dto(&copy, self.active_loadout()?.id)
    }

    pub fn loadouts_remove(&self, id: &str) -> Res<()> {
        let l = self.loadout_by_id(id)?;
        if l.id == self.active_loadout()?.id {
            return Err(invalid("Switch to another loadout before deleting the active one."));
        }
        Ok(self.vault().delete_loadout(l.id)?)
    }

    pub fn loadouts_activate(&self, id: &str) -> Res<()> {
        self.require_game_stopped()?;
        let l = self.loadout_by_id(id)?;
        self.set_kv(&format!("loadout.active.{}", l.game_id), &l.id.to_string())
    }

    pub fn loadouts_export(&self, id: &str, path: &str) -> Res<()> {
        let l = self.loadout_by_id(id)?;
        let out = new_file(path, "hzloadout")?;
        let json = self.vault().export_loadout(l.id)?;
        write_atomic(&out, json.as_bytes())
    }

    pub fn loadouts_import(&self, path: &str) -> Res<Loadout> {
        let file = existing_file(path, "hzloadout")?;
        if std::fs::metadata(&file)?.len() > MAX_LOADOUT_FILE {
            return Err(invalid("That loadout file is too large."));
        }
        let text = std::fs::read_to_string(&file).map_err(|_| invalid("That loadout file is not readable text."))?;
        let mut doc: Value = serde_json::from_str(&text).map_err(|_| invalid("That is not a loadout file."))?;
        let base = doc.get("name").and_then(Value::as_str).unwrap_or("Imported loadout").to_owned();
        let gid = self.game_row_id()?;
        // The file's own name wins unless it is taken; then number it instead of failing.
        for n in 1..20 {
            doc["name"] = Value::from(if n == 1 { base.clone() } else { format!("{base} ({n})") });
            let imported = self.vault().import_loadout(gid, &doc.to_string());
            match imported {
                Ok(l) => {
                    self.touch_loadout(l.id)?;
                    return self.loadout_dto(&l, self.active_loadout()?.id);
                }
                Err(VaultError::Conflict(_)) => {}
                Err(e) => return Err(e.into()),
            }
        }
        Err(invalid("A loadout with that name already exists."))
    }
}
