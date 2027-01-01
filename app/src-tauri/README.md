# hz-app (src-tauri)

The HorizonMods desktop shell: Tauri 2, one window, IPC commands (listed in `src/lib.rs`) wired to the `hz-*` core crates.
See `docs.md` for the state model, error mapping, security decisions and what is stubbed.

## Layout
```
src/main.rs        entry point
src/lib.rs         Tauri wiring only: plugins (single-instance, deep-link, dialog), events, deep-link focus
src/commands.rs    the commands, one line each; core calls run on a blocking thread
src/error.rs       AppError -> the text the UI shows
src/core/          all logic, no Tauri types, tested without a window
  mod.rs           Backend (state), Deps (system seams), Notifier, startup recovery
  game.rs          install detection, Atlas, running-game probe
  library.rs loadouts.rs sequence.rs settings.rs
  apply.rs bisect.rs   preview, launch (modded/stock/safe), reset to stock, Safe-launch state machine
  transfers.rs     hz-wire queue -> UI transfers, unpack + register finished downloads
  catalog.rs api.rs    gateway REST (reqwest) with an offline cache
  updates.rs account.rs workshop.rs deeplink.rs paths.rs time.rs dto.rs
```

## Data directory
`%APPDATA%\app.horizonmods.launcher` (Tauri's app data dir; shown to the user as `dataDir`):

| Path | Content |
|---|---|
| `vault.db` | SQLite (hz-vault): installed mods, loadouts, transfers, settings, notices |
| `state/` | Ledger (`ledger.jsonl`), archived ledgers, install lock - all `Reset to stock` needs |
| `staging/` | unpacked mods `<owner>__<name>@<rev>` |
| `downloads/` | in-flight `.hzpack` + `.part` files |
| `builds/` | packs built by the Workshop |
| `atlas.json` | last verified Atlas |

On Linux an AppImage also writes entries into the home folder: for the menu, for `horizon://` links and, when switched on, for
starting with the computer. A `.deb` or `.rpm` started later takes the links and the start with the computer over from it
(`take_over_from_appimage` in `src/background.rs`).

## Run
```sh
# requires pnpm 12.25.1 (see packageManager in package.json)
pnpm install
pnpm tauri dev          # Vite on :1420 + the shell (first compile takes minutes)
pnpm tauri build        # NSIS installer in target/release/bundle (needs the UI build; see docs.md)
cargo test -p hz-app    # core tests, no window
```
Without the Vite UI built, `cargo build` still works: `build.rs` creates an empty `app/ui/dist`.

A debug build shares its data folder with the installed app unless it runs with its own identifier: `cargo tauri dev --config tauri.dev.conf.json`.

Dev switches (environment variables):
`HORIZON_GATEWAY_URL` (default: the production API, also in debug builds; set `http://localhost:8787/v1` to use a local gateway; https, or http on localhost only),
`HORIZON_DEV_HANDLE` / `HORIZON_DEV_ROLE` (sign in through the gateway's dev session instead of the browser).
Both are read by debug builds only; a release build ignores them (it still reads the vault setting `gateway.url`).
The game's store ids are placeholders in hz-locate; set the real ones as JSON in the vault setting `game.spec`.

## Command status
All commands are implemented (E = tested in `core/tests.rs`; S = partly stubbed, see docs.md).

| Area | Commands | Status |
|---|---|---|
| game | status, rescan, select_install | E |
| library | list, install_from_file, uninstall, set_enabled, pin_version, set_tunable | E (tunables are written to `horizon/options/` at every launch with mods) |
| catalog | discover, search, detail, install | E (gateway faked) |
| loadouts | list, create, duplicate, remove, activate, export, import | E |
| sequence | get, set, auto_sort | E |
| apply | preview, launch (modded/stock/safe), reset_to_stock, launch_state | E (store-specific start methods: direct exe only) |
| transfers | list, pause, resume, cancel | E (pause/resume/cancel run through hz-wire, covered there) |
| updates | check, apply_mod, set_policy / apply_app | E / S |
| settings | get, update | E |
| account | get, sign_in, sign_out | S (no identity provider yet) |
| workshop | projects, create_project, scan_folder, build_pack, publish | E (gateway faked) |
| system | pick_folder, pick_file, is_online | pickers need a window (manual) |
