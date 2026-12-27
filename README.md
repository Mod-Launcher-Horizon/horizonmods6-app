# HorizonMods

Desktop mod launcher for a single-player PC game on Windows and Linux: install, order and update mods, switch between loadouts and launch the game, with a Workshop for creators. Rust core crates (`hz-*`), a Tauri 2 shell and a React UI.

Unofficial community project, not affiliated with any game publisher or developer. MIT licensed, see [LICENSE](LICENSE).

> Pre-release: there is no public build yet. Everything here moves quickly.

## What it does

- **Library and Launch:** installs packs where their manifest says (under a `horizon` folder of the game), and launches modded or vanilla.
- **Sequence, Loadouts, Updates:** control load order, save and share sets of mods, check for new versions.
- **Discover and Workshop:** browse the catalogue, and for approved creators build, check and publish packs. Everything uploaded is reviewed first, see [How packs are checked](https://horizonmods.horizon-gateway.workers.dev/docs#review).
- **Sign in with Fluxer** for the community features. Offline, the library and Launch keep working.

## Build from source

You need Windows 10 or later with WebView2, or Linux with the WebKitGTK 4.1 and GTK 3 development packages (their Ubuntu names are in `.github/workflows/ci.yml`). Then a current Rust toolchain (edition 2024), Node.js and pnpm 12.25.1.

```sh
git clone --recurse-submodules https://github.com/Mod-Launcher-Horizon/horizonmods6-app.git
cd horizonmods6-app
pnpm install
pnpm test               # UI tests
cargo test --workspace  # Rust tests
pnpm dev                # UI in the browser with mock data
pnpm tauri dev          # the real app
```

## Layout

| Path | What is there |
| --- | --- |
| `app/crates/` | Core crates: `hz-pack` (pack format and validation), `hz-apply` (installing), `hz-locate` (finding the game), `hz-vault` (local storage), `hz-atlas` (signed catalogue), `hz-index` (signed mod index), `hz-kernel`, `hz-wire`, `hz-bench`, `hz-pengvin` (`pengvin-core`, the separate program that runs the game through PengVIn on Linux) |
| `app/src-tauri/` | The Tauri shell and the IPC commands the UI calls |
| `app/ui/` | The React UI, with a mock backend for tests and the browser |
| `app/setup/` | The small setup program |
| `shared/` | Submodule: [horizonmods6-shared](https://github.com/Mod-Launcher-Horizon/horizonmods6-shared) with the pack contracts, design tokens and the spec |

The launcher never hardcodes launcher or loader ids: it renders what a hook pack declares. See `shared/docs/architecture.md`.

## Contributing and security

Read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request. To report a vulnerability, follow [SECURITY.md](SECURITY.md) and do not open a public issue.
