# horizonmods6-app

HorizonMods desktop launcher for GTA VI: Rust core crates `hz-*`, Tauri 2 shell, React UI.
Unofficial community project, not affiliated with Rockstar Games or Take-Two Interactive.
MIT licensed, see [LICENSE](LICENSE).

```sh
git clone --recurse-submodules https://github.com/Mod-Launcher-Horizon/horizonmods6-app.git
pnpm install && pnpm test && cargo test --workspace
```
The launcher never hardcodes launcher/loader ids: it renders what a hook pack declares. See `shared/docs/architecture.md`.
