# Plugin loader (proxy DLL) — design

## Intent
Mods are native DLLs placed in `horizon/plugins/` of the game folder, but nothing loads them, so they never run. Add a loader that works the same under every game port (larp, Kelvaroq, Vodka, PengVIn).

## Goals
- Every DLL in `horizon/plugins/` is loaded into the game at start, under any port that runs the game as a normal Windows process.
- The user does nothing extra: Modded launch puts the loader in place, Stock launch removes it.
- Safe launch (bisect) keeps working: it already removes mods from `plugins/`, so the loader simply finds fewer DLLs.

## Non-goals
Lua/scripting, injection from outside the process, a mod API, per-port special cases (added later only for a port that blocks the proxy).

## Approaches
- **A. Proxy DLL (chosen by the user).** A small DLL named `version.dll` beside the game exe. Windows loads it before the system one; it forwards the real `version.dll` exports and loads the plugins.
- B. Inject from the app after the game starts. Rejected: antivirus/anticheat treat it as malware, fails under Wine.

## Design
- New crate `app/crates/hz-loader`, `cdylib`, output `version.dll`, Windows x64 only. The Cargo `cdylib` is built in CI next to the app.
- On `DLL_PROCESS_ATTACH` it spawns a thread (never loads under the loader lock). The thread reads `<exe dir>/horizon/plugins.list` (written by the app: the `entry` DLLs of the switched-on plugin packs, wherever their `place` rules put them, in Sequence order) and calls `LoadLibraryExW` on each (a scan of `horizon/plugins/` was dropped: real packs install into `plugins/<author>/<name>/` and ship helper DLLs that must not be loaded as plugins); failures are logged and skipped. Log: `horizon/logs/loader.log` (one line per DLL: loaded / error code).
- Exports: forward all `version.dll` functions to `%SystemRoot%\System32\version.dll` (loaded by full path, so it cannot recurse into itself).
- App integration: the built DLL ships as a Tauri resource. At Modded/Safe launch, if any enabled mod places files under `horizon/plugins/`, the planner adds a synthetic pack `horizon-loader` that places `version.dll` at the game root. The existing deployer tracks and reverts it like any mod file, so Stock launch and uninstall restore the folder.
- Conflict: if the game folder already has an unrelated `version.dll` (another loader), do not overwrite it; the launch continues and the app shows a clear warning that plugins will not load.

## Constraints
- Only works if the port honors a DLL placed beside the game exe. Unverified for each port; the user tests on real hardware (I do not run port binaries).
- Anti-cheat/AV may flag any proxy DLL; mitigated by the DLL being open source and unsigned until code signing is done.

## Left to the builder
Exact forwarded export list (read from the Windows SDK), log rotation, UI wording of the warning, CI step to build the cdylib before bundling.

## Amendment 2026-12-19: xinput1_4.dll, not version.dll

Tried on real ports: Kelvaroq ignores both, and the ports that run the game inside their own process (larp and its forks, Darner) never look at a `version.dll`; they load XInput from their own folder first, which is how ViceHook and VISE get in (`vise_core.dll` + an `xinput1_4.dll` proxy; VISE lists CNF-Larp, Larp, Darner and others as working). So the proxy is now `xinput1_4.dll` (named exports forwarded to System32). It has to sit beside the port's exe, so it works when that is the game folder (Darner's always is). Darner also has its own `mods\` folder, which HorizonMods uses instead (see `plugin_loader::Host`). PengVIn (Linux, `.so` mods, its own folder setting) is handled separately.
