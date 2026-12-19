use crate::{Result, VaultError};
use rusqlite::Connection;

/// Append-only: never edit an entry that has shipped, add a new one.
const MIGRATIONS: &[&str] = &[
    "CREATE TABLE games (
        id INTEGER PRIMARY KEY,
        root TEXT NOT NULL UNIQUE,
        store TEXT NOT NULL,
        build TEXT
     );
     CREATE TABLE installed_mods (
        ident TEXT NOT NULL,
        rev TEXT NOT NULL,
        source TEXT NOT NULL CHECK (source IN ('local','platform')),
        size INTEGER NOT NULL CHECK (size >= 0),
        installed_at INTEGER NOT NULL,
        PRIMARY KEY (ident, rev)
     );
     CREATE TABLE loadouts (
        id INTEGER PRIMARY KEY,
        game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
        name TEXT NOT NULL,
        UNIQUE (game_id, name)
     );
     CREATE TABLE loadout_entries (
        loadout_id INTEGER NOT NULL REFERENCES loadouts(id) ON DELETE CASCADE,
        ident TEXT NOT NULL,
        position INTEGER NOT NULL CHECK (position >= 0),
        enabled INTEGER NOT NULL CHECK (enabled IN (0,1)),
        pinned_rev TEXT,
        tunables TEXT NOT NULL DEFAULT '{}',
        PRIMARY KEY (loadout_id, ident),
        UNIQUE (loadout_id, position)
     );
     CREATE TABLE transfers (
        id INTEGER PRIMARY KEY,
        url TEXT NOT NULL,
        dest TEXT NOT NULL,
        ident TEXT,
        state TEXT NOT NULL CHECK (state IN ('queued','running','paused','done','failed','cancelled')),
        bytes_done INTEGER NOT NULL DEFAULT 0,
        bytes_total INTEGER,
        error TEXT,
        created_at INTEGER NOT NULL
     );
     CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
     CREATE TABLE notices (
        id INTEGER PRIMARY KEY,
        kind TEXT NOT NULL,
        body TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        read INTEGER NOT NULL DEFAULT 0 CHECK (read IN (0,1))
     );",
];

pub fn run(conn: &Connection) -> Result<()> {
    let found: u32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let supported = MIGRATIONS.len() as u32;
    if found > supported {
        return Err(VaultError::TooNew { found, supported });
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(found as usize) {
        // DDL is transactional in SQLite, so a failed step leaves the old version intact.
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", i as u32 + 1)?;
        tx.commit()?;
    }
    Ok(())
}
