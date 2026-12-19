# hz-locate

Finds game installs, identifies the exe build, detects the running game and describes how to launch it.

## Public API
- `find_installs(&dyn Probe, &GameSpec) -> Vec<GameInstall>` - Steam (libraryfolders.vdf + appmanifest), Epic (`*.item` JSON in ProgramData), the publisher's launcher (registry `InstallFolder`); de-duplicated by root.
- `Probe` trait (files, dirs, registry strings, env) with `SystemProbe` (winreg on Windows); tests use a fake.
- `GameSpec { steam_app_id, epic_app_name, exe_name, publisher_registry_key }` - the real ids are unknown, so `Default` holds placeholders that match nothing; set real values from config.
- `identify_exe(path) -> ExeIdentity { version, sha256 }` (file version via the `windows` crate; `Unsupported` elsewhere). Pass both to `hz_atlas::identify`.
- `ProcessList` + `is_game_running`; `SystemProcesses` (toolhelp snapshot) on Windows.
- `LaunchPlan { exe, args, env, cwd }` with `direct` / `via_wrapper` / `to_command`. Loaders are data supplied by a pack, never hardcoded.

## Decisions
- Finders are best-effort: unreadable or malformed manifests are skipped, not fatal.
- Steam `installdir` and app id are validated before being used in paths.
- `vdf` is a small hand-written parser (depth-limited), enough for the two Steam file kinds.
