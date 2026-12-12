# hz-vault

SQLite persistence (rusqlite, bundled, WAL, foreign keys on).

**Public API:** `Vault::open / open_in_memory`, then typed methods for games, installed mods
(`upsert_installed`, `installed`), loadouts (`create/duplicate/rename/delete_loadout`, `set_entries`,
`entries`, `export_loadout`, `import_loadout`), transfers, settings, notices.

**Decisions**
- Migrations are an append-only list of SQL batches; `PRAGMA user_version` is the schema version. Each step runs in a transaction. A database from a newer build is refused (`TooNew`).
- Entry position is the vector index; `set_entries` replaces the whole list atomically.
- Loadout files (`hz-loadout` v1) are untrusted: format, version, idents and tunables are validated; a failed import stores nothing.
- Timestamps are passed in by the caller (no hidden clock), so tests are deterministic.
- The vault is never needed for `reset_to_stock`: that works from the Ledger alone (see hz-apply).
