use crate::SealKey;
use crate::*;
use rusqlite::{OptionalExtension, Row, params};

fn is_unique_violation(e: &rusqlite::Error) -> bool {
    matches!(e, rusqlite::Error::SqliteFailure(f, _) if f.code == rusqlite::ErrorCode::ConstraintViolation)
}

fn bad_ident(ident: &str) -> bool {
    let mut parts = ident.split('/');
    let ok = |p: Option<&str>| p.is_some_and(|s| !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'));
    !(ok(parts.next()) && ok(parts.next()) && parts.next().is_none())
}

fn transfer_state(s: &str) -> TransferState {
    match s {
        "running" => TransferState::Running,
        "paused" => TransferState::Paused,
        "done" => TransferState::Done,
        "failed" => TransferState::Failed,
        "cancelled" => TransferState::Cancelled,
        _ => TransferState::Queued, // CHECK constraint guarantees the other case
    }
}

fn row_transfer(r: &Row) -> rusqlite::Result<Transfer> {
    Ok(Transfer {
        id: r.get(0)?,
        url: r.get(1)?,
        dest: r.get(2)?,
        ident: r.get(3)?,
        state: transfer_state(&r.get::<_, String>(4)?),
        bytes_done: u64::try_from(r.get::<_, i64>(5)?).unwrap_or(0),
        bytes_total: r.get::<_, Option<i64>>(6)?.and_then(|n| u64::try_from(n).ok()),
        error: r.get(7)?,
        created_at: r.get(8)?,
    })
}

const TRANSFER_COLS: &str = "id,url,dest,ident,state,bytes_done,bytes_total,error,created_at";

impl Vault {
    // ---- games
    pub fn add_game(&self, root: &str, store: &str, build: Option<&str>) -> Result<Game> {
        match self.conn.execute("INSERT INTO games(root,store,build) VALUES (?,?,?)", params![root, store, build]) {
            Ok(_) => Ok(Game { id: self.conn.last_insert_rowid(), root: root.into(), store: store.into(), build: build.map(Into::into) }),
            Err(e) if is_unique_violation(&e) => Err(VaultError::Conflict(format!("game at {root}"))),
            Err(e) => Err(e.into()),
        }
    }

    pub fn games(&self) -> Result<Vec<Game>> {
        let mut st = self.conn.prepare("SELECT id,root,store,build FROM games ORDER BY id")?;
        let rows = st.query_map([], |r| Ok(Game { id: r.get(0)?, root: r.get(1)?, store: r.get(2)?, build: r.get(3)? }))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Forgets a game folder, with its loadouts.
    pub fn remove_game(&self, id: i64) -> Result<()> {
        match self.conn.execute("DELETE FROM games WHERE id=?", params![id])? {
            0 => Err(VaultError::NotFound(format!("game {id}"))),
            _ => Ok(()),
        }
    }

    pub fn set_game_build(&self, id: i64, build: Option<&str>) -> Result<()> {
        let n = self.conn.execute("UPDATE games SET build=? WHERE id=?", params![build, id])?;
        if n == 0 {
            return Err(VaultError::NotFound(format!("game {id}")));
        }
        Ok(())
    }

    /// The same game in another folder: its loadouts stay with it.
    pub fn move_game(&self, id: i64, root: &str, store: &str) -> Result<()> {
        match self.conn.execute("UPDATE games SET root=?, store=? WHERE id=?", params![root, store, id]) {
            Ok(0) => Err(VaultError::NotFound(format!("game {id}"))),
            Ok(_) => Ok(()),
            Err(e) if is_unique_violation(&e) => Err(VaultError::Conflict(format!("game at {root}"))),
            Err(e) => Err(e.into()),
        }
    }

    // ---- installed mods
    pub fn upsert_installed(&self, m: &InstalledMod) -> Result<()> {
        if bad_ident(&m.ident) {
            return Err(VaultError::Invalid(format!("ident {:?}", m.ident)));
        }
        self.conn.execute(
            "INSERT INTO installed_mods(ident,rev,source,size,installed_at) VALUES (?,?,?,?,?)
             ON CONFLICT(ident,rev) DO UPDATE SET source=excluded.source,size=excluded.size,installed_at=excluded.installed_at",
            params![m.ident, m.rev, m.source.as_str(), m.size as i64, m.installed_at],
        )?;
        Ok(())
    }

    pub fn installed(&self) -> Result<Vec<InstalledMod>> {
        let mut st = self.conn.prepare("SELECT ident,rev,source,size,installed_at FROM installed_mods ORDER BY ident,rev")?;
        let rows = st.query_map([], |r| {
            let source = if r.get::<_, String>(2)? == "local" { Source::Local } else { Source::Platform };
            Ok(InstalledMod { ident: r.get(0)?, rev: r.get(1)?, source, size: r.get::<_, i64>(3)? as u64, installed_at: r.get(4)? })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn remove_installed(&self, ident: &str, rev: &str) -> Result<bool> {
        Ok(self.conn.execute("DELETE FROM installed_mods WHERE ident=? AND rev=?", params![ident, rev])? > 0)
    }

    // ---- loadouts
    pub fn create_loadout(&self, game_id: i64, name: &str) -> Result<Loadout> {
        if name.trim().is_empty() {
            return Err(VaultError::Invalid("loadout name".into()));
        }
        match self.conn.execute("INSERT INTO loadouts(game_id,name) VALUES (?,?)", params![game_id, name]) {
            Ok(_) => Ok(Loadout { id: self.conn.last_insert_rowid(), game_id, name: name.into() }),
            Err(e) if is_unique_violation(&e) => Err(VaultError::Conflict(format!("loadout {name:?} (or unknown game)"))),
            Err(e) => Err(e.into()),
        }
    }

    pub fn loadouts(&self, game_id: i64) -> Result<Vec<Loadout>> {
        let mut st = self.conn.prepare("SELECT id,game_id,name FROM loadouts WHERE game_id=? ORDER BY id")?;
        let rows = st.query_map([game_id], |r| Ok(Loadout { id: r.get(0)?, game_id: r.get(1)?, name: r.get(2)? }))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn loadout(&self, id: i64) -> Result<Loadout> {
        self.conn
            .query_row("SELECT id,game_id,name FROM loadouts WHERE id=?", [id], |r| Ok(Loadout { id: r.get(0)?, game_id: r.get(1)?, name: r.get(2)? }))
            .optional()?
            .ok_or_else(|| VaultError::NotFound(format!("loadout {id}")))
    }

    pub fn rename_loadout(&self, id: i64, name: &str) -> Result<()> {
        match self.conn.execute("UPDATE loadouts SET name=? WHERE id=?", params![name, id]) {
            Ok(0) => Err(VaultError::NotFound(format!("loadout {id}"))),
            Ok(_) => Ok(()),
            Err(e) if is_unique_violation(&e) => Err(VaultError::Conflict(format!("loadout {name:?}"))),
            Err(e) => Err(e.into()),
        }
    }

    pub fn delete_loadout(&self, id: i64) -> Result<()> {
        if self.conn.execute("DELETE FROM loadouts WHERE id=?", [id])? == 0 {
            return Err(VaultError::NotFound(format!("loadout {id}")));
        }
        Ok(())
    }

    /// Replaces the whole ordered entry list atomically.
    pub fn set_entries(&self, loadout_id: i64, entries: &[Entry]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        self.put_entries(loadout_id, entries)?;
        Ok(tx.commit()?)
    }

    /// Call it inside a transaction.
    fn put_entries(&self, loadout_id: i64, entries: &[Entry]) -> Result<()> {
        let mut seen = std::collections::HashSet::new();
        for e in entries {
            if bad_ident(&e.ident) {
                return Err(VaultError::Invalid(format!("ident {:?}", e.ident)));
            }
            if !e.tunables.is_object() {
                return Err(VaultError::Invalid(format!("tunables of {} must be an object", e.ident)));
            }
            if !seen.insert(&e.ident) {
                return Err(VaultError::Invalid(format!("duplicate entry {}", e.ident)));
            }
        }
        self.loadout(loadout_id)?;
        self.conn.execute("DELETE FROM loadout_entries WHERE loadout_id=?", [loadout_id])?;
        for (pos, e) in entries.iter().enumerate() {
            self.conn.execute(
                "INSERT INTO loadout_entries(loadout_id,ident,position,enabled,pinned_rev,tunables) VALUES (?,?,?,?,?,?)",
                params![loadout_id, e.ident, pos as i64, e.enabled, e.pinned_rev, serde_json::to_string(&e.tunables)?],
            )?;
        }
        Ok(())
    }

    pub fn entries(&self, loadout_id: i64) -> Result<Vec<Entry>> {
        let mut st = self
            .conn
            .prepare("SELECT ident,enabled,pinned_rev,tunables FROM loadout_entries WHERE loadout_id=? ORDER BY position")?;
        let rows = st.query_map([loadout_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?, r.get(2)?, r.get::<_, String>(3)?)))?;
        let mut out = Vec::new();
        for row in rows {
            let (ident, enabled, pinned_rev, tunables) = row?;
            out.push(Entry { ident, enabled, pinned_rev, tunables: serde_json::from_str(&tunables)? });
        }
        Ok(out)
    }

    pub fn duplicate_loadout(&self, id: i64, new_name: &str) -> Result<Loadout> {
        let src = self.loadout(id)?;
        let entries = self.entries(id)?;
        self.create_loadout_with(src.game_id, new_name, &entries)
    }

    /// A loadout with these entries, or none at all when they cannot be stored (a full disk, a name that is not a mod's) or the
    /// app ends in between.
    pub fn create_loadout_with(&self, game_id: i64, name: &str, entries: &[Entry]) -> Result<Loadout> {
        let tx = self.conn.unchecked_transaction()?;
        let l = self.create_loadout(game_id, name)?;
        self.put_entries(l.id, entries)?;
        tx.commit()?;
        Ok(l)
    }

    pub fn export_loadout(&self, id: i64) -> Result<String> {
        let l = self.loadout(id)?;
        let file = LoadoutFile { format: LOADOUT_FORMAT.into(), version: LOADOUT_VERSION, name: l.name, entries: self.entries(id)? };
        Ok(serde_json::to_string_pretty(&file)?)
    }

    /// The file is untrusted: format, version, idents and tunables are validated before anything is stored.
    pub fn import_loadout(&self, game_id: i64, json: &str) -> Result<Loadout> {
        let file: LoadoutFile = serde_json::from_str(json)?;
        if file.format != LOADOUT_FORMAT || file.version != LOADOUT_VERSION {
            return Err(VaultError::Invalid(format!("unsupported loadout file {} v{}", file.format, file.version)));
        }
        self.create_loadout_with(game_id, &file.name, &file.entries)
    }

    // ---- transfers
    pub fn add_transfer(&self, url: &str, dest: &str, ident: Option<&str>, now: i64) -> Result<Transfer> {
        self.conn.execute(
            "INSERT INTO transfers(url,dest,ident,state,created_at) VALUES (?,?,?,'queued',?)",
            params![url, dest, ident, now],
        )?;
        self.transfer(self.conn.last_insert_rowid())
    }

    pub fn transfer(&self, id: i64) -> Result<Transfer> {
        self.conn
            .query_row(&format!("SELECT {TRANSFER_COLS} FROM transfers WHERE id=?"), [id], row_transfer)
            .optional()?
            .ok_or_else(|| VaultError::NotFound(format!("transfer {id}")))
    }

    pub fn transfers(&self) -> Result<Vec<Transfer>> {
        let mut st = self.conn.prepare(&format!("SELECT {TRANSFER_COLS} FROM transfers ORDER BY id"))?;
        let rows = st.query_map([], row_transfer)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn update_transfer(&self, id: i64, state: TransferState, bytes_done: u64, bytes_total: Option<u64>, error: Option<&str>) -> Result<()> {
        let n = self.conn.execute(
            "UPDATE transfers SET state=?,bytes_done=?,bytes_total=?,error=? WHERE id=?",
            params![state.as_str(), bytes_done as i64, bytes_total.map(|t| t as i64), error, id],
        )?;
        if n == 0 {
            return Err(VaultError::NotFound(format!("transfer {id}")));
        }
        Ok(())
    }

    /// After a crash nothing is really running: demote to queued so the queue can restart them.
    pub fn requeue_interrupted_transfers(&self) -> Result<usize> {
        Ok(self.conn.execute("UPDATE transfers SET state='queued' WHERE state='running'", [])?)
    }

    // ---- settings
    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute("INSERT INTO settings(key,value) VALUES (?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [key, value])?;
        Ok(())
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT value FROM settings WHERE key=?", [key], |r| r.get(0)).optional()?)
    }

    /// Deletes every setting whose key starts with `prefix` (a cache that must not outlive a sign-in). Returns how many.
    pub fn clear_settings_prefix(&self, prefix: &str) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM settings WHERE substr(key, 1, length(?1)) = ?1", [prefix])?)
    }

    // ---- secrets: settings sealed for the signed-in user (see secret.rs)
    /// Stores a secret sealed; "" clears it. What it replaces is overwritten on disk too (freed space zeroed, the WAL file
    /// emptied), so an old token does not linger in vault.db.
    pub fn set_secret(&self, key: &str, value: &str, seal: Option<&SealKey>) -> Result<()> {
        let stored = if value.is_empty() { String::new() } else { crate::secret::seal(value, seal)? };
        self.conn.pragma_update(None, "secure_delete", true)?;
        self.set_setting(key, &stored)?;
        self.conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(())
    }

    /// A secret stored with `set_secret`. One kept in plain text that can now be sealed is returned and sealed in its place.
    pub fn secret(&self, key: &str, seal: Option<&SealKey>) -> Result<Option<String>> {
        let Some(stored) = self.setting(key)?.filter(|s| !s.is_empty()) else { return Ok(None) };
        match crate::secret::open(&stored, seal)? {
            crate::secret::Opened::Current(s) => Ok(Some(s)),
            crate::secret::Opened::Legacy(s) => {
                self.set_secret(key, &s, seal)?;
                Ok(Some(s))
            }
        }
    }

    /// Whether the secret stored under `key` can only be read with the key from the password store.
    pub fn secret_needs_key(&self, key: &str) -> Result<bool> {
        Ok(self.setting(key)?.is_some_and(|s| crate::secret::needs_key(&s)))
    }

    // ---- notices
    pub fn add_notice(&self, kind: &str, body: &str, now: i64) -> Result<i64> {
        self.conn.execute("INSERT INTO notices(kind,body,created_at) VALUES (?,?,?)", params![kind, body, now])?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn notices(&self, unread_only: bool) -> Result<Vec<Notice>> {
        let sql = if unread_only {
            "SELECT id,kind,body,created_at,read FROM notices WHERE read=0 ORDER BY id DESC"
        } else {
            "SELECT id,kind,body,created_at,read FROM notices ORDER BY id DESC"
        };
        let mut st = self.conn.prepare(sql)?;
        let rows = st.query_map([], |r| Ok(Notice { id: r.get(0)?, kind: r.get(1)?, body: r.get(2)?, created_at: r.get(3)?, read: r.get(4)? }))?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn mark_notice_read(&self, id: i64) -> Result<()> {
        self.conn.execute("UPDATE notices SET read=1 WHERE id=?", [id])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn vault() -> (Vault, Game) {
        let v = Vault::open_in_memory().unwrap();
        let g = v.add_game("C:/Games/Game", "steam", Some("1.0")).unwrap();
        (v, g)
    }

    fn entry(id: &str, enabled: bool) -> Entry {
        Entry { ident: id.into(), enabled, pinned_rev: None, tunables: json!({}) }
    }

    #[test]
    fn migrations_are_idempotent_and_versioned() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("v.db");
        let v = Vault::open(&p).unwrap();
        v.add_game("a", "steam", None).unwrap();
        let ver = v.schema_version().unwrap();
        drop(v);
        let v = Vault::open(&p).unwrap();
        assert_eq!(v.schema_version().unwrap(), ver);
        assert_eq!(v.games().unwrap().len(), 1);
    }

    /// Once the loadout is there nothing more gets done for it, as when the app or the PC ends at that moment.
    #[test]
    fn a_loadout_is_made_with_its_mods_or_not_at_all() {
        let (v, g) = vault();
        v.conn.execute_batch("CREATE TEMP TRIGGER ended BEFORE DELETE ON main.loadouts BEGIN SELECT RAISE(ABORT, 'ended'); END;").unwrap();
        assert!(v.create_loadout_with(g.id, "Shared", &[entry("a/one", true), entry("not a mod", true)]).is_err());
        assert!(v.loadouts(g.id).unwrap().is_empty(), "no empty loadout of that name stays");
        let l = v.create_loadout_with(g.id, "Shared", &[entry("a/one", true)]).unwrap();
        assert_eq!(v.entries(l.id).unwrap(), [entry("a/one", true)]);
    }

    #[test]
    fn newer_schema_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("v.db");
        drop(Vault::open(&p).unwrap());
        rusqlite::Connection::open(&p).unwrap().pragma_update(None, "user_version", 99).unwrap();
        assert!(matches!(Vault::open(&p), Err(VaultError::TooNew { found: 99, .. })));
    }

    #[test]
    fn constraints() {
        let (v, g) = vault();
        assert!(matches!(v.add_game("C:/Games/Game", "epic", None), Err(VaultError::Conflict(_))));
        v.create_loadout(g.id, "main").unwrap();
        assert!(matches!(v.create_loadout(g.id, "main"), Err(VaultError::Conflict(_))));
        assert!(matches!(v.create_loadout(999, "x"), Err(VaultError::Conflict(_))));
        let bad = InstalledMod { ident: "nope".into(), rev: "1.0.0".into(), source: Source::Local, size: 1, installed_at: 0 };
        assert!(matches!(v.upsert_installed(&bad), Err(VaultError::Invalid(_))));
    }

    #[test]
    fn installed_upsert_and_remove() {
        let (v, _) = vault();
        let mut m = InstalledMod { ident: "a/b".into(), rev: "1.0.0".into(), source: Source::Local, size: 10, installed_at: 5 };
        v.upsert_installed(&m).unwrap();
        m.size = 20;
        v.upsert_installed(&m).unwrap();
        assert_eq!(v.installed().unwrap(), vec![m.clone()]);
        assert!(v.remove_installed("a/b", "1.0.0").unwrap());
        assert!(!v.remove_installed("a/b", "1.0.0").unwrap());
    }

    #[test]
    fn entries_keep_order_and_reject_duplicates() {
        let (v, g) = vault();
        let l = v.create_loadout(g.id, "main").unwrap();
        let es = vec![entry("b/two", true), entry("a/one", false)];
        v.set_entries(l.id, &es).unwrap();
        assert_eq!(v.entries(l.id).unwrap(), es);
        assert!(v.set_entries(l.id, &[entry("a/one", true), entry("a/one", true)]).is_err());
        assert_eq!(v.entries(l.id).unwrap(), es, "failed replace leaves old list");
    }

    #[test]
    fn duplicate_is_independent() {
        let (v, g) = vault();
        let l = v.create_loadout(g.id, "main").unwrap();
        let mut e = entry("a/one", true);
        e.pinned_rev = Some("1.2.3".into());
        e.tunables = json!({"speed": 3});
        v.set_entries(l.id, &[e.clone()]).unwrap();
        let c = v.duplicate_loadout(l.id, "copy").unwrap();
        assert_eq!(v.entries(c.id).unwrap(), vec![e]);
        v.set_entries(c.id, &[]).unwrap();
        assert_eq!(v.entries(l.id).unwrap().len(), 1);
        v.delete_loadout(l.id).unwrap();
        assert_eq!(v.entries(c.id).unwrap().len(), 0);
    }

    #[test]
    fn export_import_roundtrip_and_validation() {
        let (v, g) = vault();
        let l = v.create_loadout(g.id, "main").unwrap();
        let mut e = entry("a/one", true);
        e.tunables = json!({"k": [1, 2]});
        v.set_entries(l.id, &[e.clone(), entry("c/three", false)]).unwrap();
        let json = v.export_loadout(l.id).unwrap();
        v.rename_loadout(l.id, "old").unwrap();
        let imp = v.import_loadout(g.id, &json).unwrap();
        assert_eq!(imp.name, "main");
        assert_eq!(v.entries(imp.id).unwrap(), v.entries(l.id).unwrap());
        // same name again -> conflict, nothing half-stored
        assert!(matches!(v.import_loadout(g.id, &json), Err(VaultError::Conflict(_))));
        let wrong = json.replace("hz-loadout", "other").replace("\"main\"", "\"x\"");
        assert!(matches!(v.import_loadout(g.id, &wrong), Err(VaultError::Invalid(_))));
        let evil = json.replace("a/one", "../etc").replace("\"main\"", "\"y\"");
        assert!(v.import_loadout(g.id, &evil).is_err());
        assert_eq!(v.loadouts(g.id).unwrap().len(), 2, "failed import is rolled back");
    }

    #[test]
    fn transfers_settings_notices() {
        let (v, _) = vault();
        let t = v.add_transfer("http://x/a", "a.hzpack", Some("a/b"), 7).unwrap();
        v.update_transfer(t.id, TransferState::Running, 5, Some(10), None).unwrap();
        assert_eq!(v.requeue_interrupted_transfers().unwrap(), 1);
        let t = v.transfer(t.id).unwrap();
        assert_eq!((t.state, t.bytes_done, t.bytes_total), (TransferState::Queued, 5, Some(10)));
        assert!(matches!(v.transfer(99), Err(VaultError::NotFound(_))));

        assert_eq!(v.setting("k").unwrap(), None);
        v.set_setting("k", "1").unwrap();
        v.set_setting("k", "2").unwrap();
        assert_eq!(v.setting("k").unwrap().as_deref(), Some("2"));

        let n = v.add_notice("update", "hi", 1).unwrap();
        assert_eq!(v.notices(true).unwrap().len(), 1);
        v.mark_notice_read(n).unwrap();
        assert!(v.notices(true).unwrap().is_empty());
        assert_eq!(v.notices(false).unwrap().len(), 1);
    }

    #[test]
    fn a_prefix_clears_only_its_own_settings() {
        let (v, _) = vault();
        for k in ["cache.discover", "cache.detail.ann/x", "cache", "cachet", "account.handle"] {
            v.set_setting(k, "1").unwrap();
        }
        assert_eq!(v.clear_settings_prefix("cache.").unwrap(), 2);
        assert_eq!(v.setting("cache.discover").unwrap(), None);
        assert!(["cache", "cachet", "account.handle"].iter().all(|k| v.setting(k).unwrap().is_some()));
    }

    #[test]
    fn a_secret_is_sealed_and_a_plain_one_from_before_is_sealed_on_first_read() {
        let (v, _) = vault();
        v.set_secret("account.token", "tok-abc", None).unwrap();
        assert_eq!(v.secret("account.token", None).unwrap().as_deref(), Some("tok-abc"));
        let raw = v.setting("account.token").unwrap().unwrap();
        assert!(raw.starts_with(if cfg!(windows) { "dpapi:" } else { "plain:" }), "{raw}");

        v.set_setting("account.token", "old-plain").unwrap(); // as an older version left it
        assert_eq!(v.secret("account.token", None).unwrap().as_deref(), Some("old-plain"));
        let raw = v.setting("account.token").unwrap().unwrap();
        assert_ne!(raw, "old-plain");
        assert_eq!(v.secret("account.token", None).unwrap().as_deref(), Some("old-plain"));

        v.set_secret("account.token", "", None).unwrap();
        assert_eq!(v.secret("account.token", None).unwrap(), None);
    }

    #[test]
    fn a_cleared_secret_leaves_no_copy_in_the_database_files() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("v.db");
        let v = Vault::open(&p).unwrap();
        let secret = "SECRET-TOKEN-4f1c9a7e2b";
        let on_disk = || [p.clone(), p.with_extension("db-wal")].iter().any(|f| std::fs::read(f).is_ok_and(|b| b.windows(secret.len()).any(|w| w == secret.as_bytes())));
        // an older version stored it in plain text, and it reached the database file
        v.set_setting("account.token", secret).unwrap();
        v.conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())).unwrap();
        assert!(on_disk(), "the test needs the plain token on disk first");
        v.set_secret("account.token", "", None).unwrap();
        assert!(!on_disk(), "signing out must not leave the token in vault.db or its WAL");

        // the same when it is sealed on first read instead
        v.set_setting("account.token", secret).unwrap();
        v.conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(())).unwrap();
        assert_eq!(v.secret("account.token", None).unwrap().as_deref(), Some(secret));
        assert_eq!(on_disk(), cfg!(not(windows)), "on Windows only the sealed form is left");
    }

    #[cfg(not(windows))]
    #[test]
    fn a_token_kept_in_plain_text_leaves_the_disk_once_there_is_a_key() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("v.db");
        let v = Vault::open(&p).unwrap();
        let (secret, key) = ("SECRET-TOKEN-4f1c9a7e2b", SealKey([3; 32]));
        let on_disk = || [p.clone(), p.with_extension("db-wal")].iter().any(|f| std::fs::read(f).is_ok_and(|b| b.windows(secret.len()).any(|w| w == secret.as_bytes())));
        v.set_secret("account.token", secret, None).unwrap();
        assert!(on_disk() && !v.secret_needs_key("account.token").unwrap());
        assert_eq!(v.secret("account.token", Some(&key)).unwrap().as_deref(), Some(secret));
        assert!(!on_disk() && v.secret_needs_key("account.token").unwrap());
        assert_eq!(v.secret("account.token", Some(&key)).unwrap().as_deref(), Some(secret));
        assert!(v.secret("account.token", None).is_err());
        assert!(v.secret_needs_key("account.token").unwrap(), "a failed read changes nothing");
    }
}
