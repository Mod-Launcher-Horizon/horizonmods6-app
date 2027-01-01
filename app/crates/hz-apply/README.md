# hz-apply

Stage -> Plan -> Apply for a game folder, with a crash-safe Ledger.

**Public API**
- `stage(pack, staging_root, expect_sha256)`: validates every zip entry (own `SafePath` rules: no `..`, drives, backslashes, `:`/ADS, reserved Windows names, symlinks, duplicates, size/entry caps), extracts to a temp dir and renames to `<author>__<slug>@<rev>`. Idempotent.
- `plan(&[PlanMod])`: orders by Sequence (kernel `sequence`, `needs` as prerequisites), expands `place` rules, later mod wins; `Plan::conflicts` lists file -> winner + losers (case-insensitive).
- `Deployer::{apply, recover, reset_to_stock, verify, state}` and the free `reset_to_stock(state_dir, ..)`. The Ledger stays open during an apply; every record that announces a change is on disk before the change.
- `Fs` trait (all mutations; `RealFs`) and `RunningProbe` are the seams for tests and the shell.

**Ledger** (`<state_dir>/ledger.jsonl`, JSON lines): `Begin`, then intent records `Mkdir`/`Backup`/`Place` that are fsynced BEFORE the matching change, `Placed` (size/mtime for `verify`), `Commit`. Originals are moved into `<game>/.hz-backup/`.

**Decisions**
- Undo is idempotent and decided from disk state, replayed newest-first from the Ledger alone (game root, paths and backups are all in it; paths are re-validated). A repeated undo never deletes a restored original.
- One ledger = one deployment. `apply` first undoes the current one; after a crash, `recover` always lands on stock (or leaves a committed apply alone) - it rolls back rather than rolling forward. A finished undo archives the ledger as `ledger-<id>.archived.jsonl` (the newest 20 are kept).
- A torn last line is dropped; garbage elsewhere is an error (dropping a `Backup` record could lose a user file).
- Hardlink first, copy on any link failure (other volume, FAT). Backups use `rename`, which is why they live inside the game folder (same volume). Hardlinked files share bytes with staging, so a mod that edits its own files in place also edits staging; `verify(deep)` compares content to staging.
- Install lock is `File::try_lock` on `apply.lock` (OS releases it on crash). Mutations refuse while the `RunningProbe` says the game runs.
- Tests inject a sticky failure at every mutation (a simulated crash), then check `recover` and `reset_to_stock` give a byte-exact stock folder, including crashes during recovery.
- `Begin` also records where the game folder really was. When it is a link, a junction or a drive letter that leads to another copy of the game by now (or nowhere), the undo happens in the copy the mods were put in, unless they came along to the new place.

Known gaps: hash of originals is not recorded (size only); symlink deployment is not implemented.
