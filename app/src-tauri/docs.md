# hz-app: state model, errors, security, stubs

## State model
`Backend` (one per app, `Arc`, managed by Tauri) owns everything; commands are `fn(&Backend, args) -> Result<T, AppError>`.

- **Vault** (`Mutex<Vault>`): the only database. Settings and small caches are JSON strings in its `settings` table
  (`settings`, `game.active`, `loadout.active.<game>`, `sequence.locked.<loadout>`, `update.policy.<ident>`,
  `cache.discover`, `cache.detail.<ident>`, `cache.workshop`, `account.*`, `gateway.url`, `game.spec`). 18+ catalog pages are cached
  apart (`cache.discover.18`, `cache.detail.18.<ident>`), and every `cache.*` key goes at sign-out and when the session ends.
- **GameCache**: installs from the last scan (with exe identity), the active id, the Atlas (disk copy or fetched this session).
  Scanning hashes the exe, so it runs in the background thread at start and on `rescan`, never in `status`.
- **Active loadout** = vault loadout chosen per game. Its entries are the library state (enabled, pinned rev, options) and the
  Sequence (order). `active_entries` reconciles entries with installed mods on every read: new mods are appended switched off,
  uninstalled ones dropped. The UI therefore always sees every installed mod.
- **LaunchCtl**: the `LaunchState` the UI shows plus the Safe-launch `Bisect` session. A launch goes
  applying -> verifying -> starting -> running; a watcher thread waits for the process and settles the state.
- **Book** (transfers): session list; rows from earlier sessions are loaded from the vault (unfinished ones become `failed`
  because their download ticket is gone; installing again resumes from the `.part` file). hz-wire events go through a channel to a
  pump thread, which updates the book, persists state changes, emits `hz://transfers` (throttled to 150 ms for progress) and
  hands finished downloads to an unpack thread.
- Events emitted (`hz://<name>`): `transfers`, `game`, `launch`, `workshop`, `online` as in `contract.ts`, plus `deeplink`
  (validated `horizon://` request; the UI may show a confirmation, nothing installs from it).
- Background thread: Atlas refresh + game scan at start, then every 30 s: retry the Atlas when offline (this is how the online
  flag recovers) and refresh Workshop status while a version is in review.

### Safe launch
`bisect.rs` is a pure state machine. Suspects start as all enabled mods in planned (dependency) order. Each launch enables
everything cleared so far plus the first half of the suspects, so every trial is closed under dependencies. A non-zero exit of the
game process counts as a crash: the trial becomes the suspect list; a clean exit clears the trial. One suspect left and crashing =
culprit. The session is dropped when the enabled set changes, a modded launch happens, or a verdict is reached. A pair of mods
that only crash together is blamed on the later one (stated in the message when nothing is isolated).

## Error mapping
Core returns `hz_kernel::AppError`. `error::user_message` turns it into the single string the UI toasts
(prefix per code, e.g. "Blocked for your safety: ..."). Crate errors convert with the existing `From` impls (`ApplyError`,
`VaultError`, `WireError`). Network failures carry `context.kind = "network"`; those flip the `online` flag (and event) and
trigger the cache fallback. Gateway error bodies (`{"error":{"message"}}`) are shown as sent. Panics are not part of the
design: no `unwrap` outside tests, poisoned locks are recovered.

## Windows installer
- **An update on Windows that can't be installed** starts the version that is there again (`.onInstFailed` in `installer/hooks.nsh`): the launcher closed itself for it. A program file that a virus scanner or a backup holds is waited for, up to five seconds. The trial copy of the program (`hz-app.new`) is taken away there too: a full disk ends the installer before it gets to that line.
- The installer's own pages (shown by Setup without WebView2, or when it is started by itself) have "Do not uninstall" chosen over another version (`KeepWhatIsInstalled`): uninstalling first takes the mods out of the game.
- The uninstaller speaks the language the installer used (`NSIS_HOOK_POSTINSTALL`), also when Setup ran it without a window; without it, removing HorizonMods began with a window "Please select a language".
- **When the installer ends without installing**, Setup (`app/setup`) says why from its exit code (`stopped`): 2 is NSIS's "aborted by script", which is a file that can't be written (a full disk, a program file in use).

## Security decisions
- **Paths from the UI are untrusted**: `paths::existing_file/existing_dir/new_file` canonicalize (resolving links), require the
  right type and extension, and write via temp file + rename. Pack contents go through `hz_apply::stage` / `hz_pack` (zip-slip,
  symlinks, size and ratio limits, reserved names).
- **Deep links** (`horizon://mod|install|bundle|auth`) are parsed strictly in `deeplink.rs` and only focus the window and emit an
  event. Nothing is installed or opened from a link; `catalog_install` is the only way to queue a download and it is a user action.
- **Downloads**: the ticket URL must have the gateway's origin; size and SHA-256 come from the gateway and are verified by
  hz-wire and again by stage; the unpacked manifest must be exactly the requested `ident@rev`.
- **Gateway URL**: https, or http only for localhost, no credentials. Search/detail inputs are validated before they reach the URL.
- **Atlas** is verified (ed25519) before it is stored or used; a bad one leaves the previous copy in place. The embedded key is
  the DEV key (see hz-atlas); a release build must replace it.
- **Tauri**: CSP is `default-src 'self'` with no remote scripts; the capability grants the window only event listening and its
  own window controls; every other power is a command. Dialogs are opened from Rust (`blocking_pick_*`), not from the webview.
- **Tokens**: the session token is sealed with Windows DPAPI for the signed-in Windows user (`hz_vault` `set_secret`, stored as
  `dpapi:<base64>`), so a copy of vault.db is no use on another account or PC. A plain token left by an older version is sealed the
  first time it is read. Signing out (and an expired session) overwrites it with secure_delete and empties the WAL file. On
  Linux it is sealed with AES-256-GCM (`keyring:<base64>`) under a random key kept in the desktop's password store through the
  Secret Service (`core/keyring.rs`): KWallet, GNOME Keyring, KeePassXC. The store is asked on a thread of its own, since it may
  show its password window. Without a store, or with one that stays locked, signing in still works: the token is kept as
  `plain:<token>`, the person is told, and it is sealed at a later start. Neither DPAPI nor the password store stops a program
  that runs as the same person while the store is open, which includes mods with native code.
- **Removing HorizonMods on Windows** runs `hz-app.exe --reset-to-stock` first (`installer/hooks.nsh`): no window, exit code 0 when the game is stock, 1 when it did not work (the game runs), 2 when files are left. Not on an update. CI installs, places a mod, uninstalls and looks (`windows-installer`).
- Copies made when the folder is chosen (`hz_saves_protect`), dropped on the app (`hz_saves_import`, never written into the game's folder) or made by hand are never pruned; neither is the newest one made before putting a copy back.
- `hz-app --export-saves <dir>` is what the Windows uninstaller runs when the person asks to keep them.
- `hz_saves_find` (`saves_find.rs`) reads names and times only, in the usual places, the game folder and the port's folder.
- **Reset to stock** uses only `hz_apply::reset_to_stock(state_dir, ..)`: no vault, no account, no network. A damaged database is
  moved aside as `vault.corrupt-<time>.db` at start and a fresh one is created (or an in-memory one if that fails), with a notice.
- Startup runs `Deployer::recover()` first: an interrupted apply is rolled back to stock, a complete one is left alone.

## Known gaps / stubbed
- **Window chrome**: frameless (`decorations: false`). The top bar in `app/ui` (Shell.tsx) is the title bar: `data-tauri-drag-region` plus its own minimize/maximize/close buttons, allowed in `capabilities/default.json`. The browser preview shows no window buttons.
- Account sign-in: the browser flow with PKCE (S256). `auth.state` holds `<state> <started> <verifier>`; the start page gets
  `challenge` = base64url(SHA-256(verifier)), the `/auth/exchange` body the verifier. Debug builds can use the gateway's dev session
  instead (env vars in README).
- App updater (`hz_updates_apply_app`) downloads a signed update, reports it through `appUpdate` and restarts. It waits while the game
  runs, a port is installed or mods download.
- Launch starts the game exe directly (`LaunchPlan::direct`) unless a switched-on `hook` pack declares `launch{exe,args}`: then that
  installed file runs with the args and the game exe last (`via_wrapper`). Two loaders on is refused; Safe launch never blames the loader;
  Stock launch ignores it. Store-specific start methods are not wired. shortcut: a loader that hands off and exits ends the "launch" state early.
- **Installing on Windows** first tries whether the program can be written to the chosen folder (`NSIS_HOOK_PREINSTALL`). If not, it ends with an error before anything is registered, and an installed version stays as it was.
- Setup (`app/setup`) can leave `setup.json` next to hz-app.exe; `hz_system_loader_wanted` reads it once and the UI offers the loader list
  (catalog packs of class hook). No loader is bundled or hardcoded.
- `hz_ports_list` returns the short hand-picked list and the names of the graphics adapters, to tell NVIDIA from AMD. Listing
  downloads nothing; `hz_ports_install` does, after the person agreed.
- Cores (`core_api.rs`) are separate programs, some under the GPL, and are only reached through the core API of the public repository
  `horizonmods6-core-api`: the `horizon-core.json` of the package, `<engine> horizon-core check|run` with a JSON request, and a file of
  events. Never copy or link a core's code, or that repository's helper crate, into the app: its own client is all it needs. A core
  with the feature `plugins` gets the plugins it can load (`plugin_types`) in the request; for every other port the `xinput1_4.dll` proxy goes beside the engine.
- PengVIn (Linux only, Radicle id fixed in `port_pengvin.rs`): `hz_ports_install` checks the tools, runs `rad clone` and the author's `install.sh` (no DISPLAY, so it does not open the program). `hz_ports_detect` and `hz_ports_use_existing` find a PengVIn the person installed themselves (`~/.local/share/PengVIn/current/pengvin`). No other Radicle address is ever installed.
- `pengvin-core` (crate `hz-pengvin`, built by `build.rs` and carried in the app like the plugin loader) is the core that runs the game through PengVIn. It is written to `<data>/cores/pengvin` when the port is added and renewed before a launch. It gives PengVIn a mods folder of its own (`<data>/cores/pengvin/mods`), with the switched-on `.so` plugins copied in; mods' settings stay in its `.pengvin`.
- A core's check may name its save folder: snapshots then copy that one, unless the person ever chose a folder or switched copies off.
- Followed ports (`hz_ports_follow` and friends, kv `ports.followed`): the newest commit of the repository is stored as what the person has;
  `hz_ports_check` (run by the UI a few seconds after start) compares it with GitHub / codeberg.org APIs (no token) and the UI shows
  "Port update is ready". Other hosts are refused. Any commit counts as an update.
- `hz_ports_plan` / `hz_ports_install`: only ports whose latest releases (10 newest, GitHub and Codeberg) publish a ready-to-run `.exe` (a port launcher like any single-file
  program). The `.exe` is chosen by rules (not setup/install/update, not linux/mac, not made for another card than the detected one; launcher/windows names preferred, then the
  smaller file). The SHA-256 is the one GitHub shows for the file, else the release checksum file; with neither, install only with the person's explicit `allowUnverified`.
  Streamed to disk, kept as `<data>/ports/<owner>__<repo>/<tag>/<file>.exe`, set as a standalone Launcher, and the port is followed. Nothing is run by HorizonMods; the checksum
  proves integrity, not trust, so the person confirms first. shortcut: zip ports, `.cmd` launchers and installers are not handled (open the repository instead).
- Linux packages: `.deb` and `.rpm` bring their own entry for the application menu. An AppImage writes one at start (`menu.rs`: `hz-app.desktop` and its icon in `~/.local/share`), pointing at where the file is now; the entry hides once the file is deleted.
- Linux: a folder or file that is on disk under another letter case keeps its name there (`hz_apply::plan_in`), a game or save folder picked through a link is taken by its real path, and a mod loader that is an `.exe` is started through the launcher (wine) with the game after it.
- Hand-off: when a launcher or mod loader starts the game, its process may end while the game goes on. The launch then stays `running` until the game exe has appeared (up to 25 s) and gone again, so play time is counted and "closed" is not shown early.
- Dependents: `library_set_enabled(false)` and `library_uninstall` refuse while a switched-on mod `needs` that mod, naming it, instead of failing at the next launch.
- Launcher `standalone`: ports ship their own launcher that finds the game by itself and rejects extra arguments, so a standalone launcher is started alone (cwd = its own folder) with only the saved arguments; others get the game exe as the last argument. Ports installed by `hz_ports_install` are standalone; a launcher saved before the option existed inside `<data>/ports` counts as standalone.
- `Settings.deploy`: `hardlink` links files and copies when it cannot; `copy` always copies. Text files people edit (.ini, .cfg, .json and
  the like) are copied either way. A change made to one in the game folder is stored beside the Ledger (`edits/`) when the mods are taken out, and used
  again by the next apply of the same stored file; deleting the file, or installing the mod again, brings back the mod's own.
- Option (tunable) values are validated and stored per loadout; every launch with mods writes them to `horizon/options/<owner>__<name>.json` in the game folder (`core/options.rs`).
- Workshop upload sends the pack in one request (gateway limit 100 MiB), not 64 MiB chunks. Yanked versions are shown as `rejected`
  with a note because the UI has no yanked state.
- Dependencies are not auto-installed; a missing need is reported when planning.
- Real game identifiers in `GameSpec` are placeholders (hz-locate): until `game.spec` is set no install is found on a real machine.
- No Tauri-level integration test (needs a window); pickers and deep-link registration are manual checks.
