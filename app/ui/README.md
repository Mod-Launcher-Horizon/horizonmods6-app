# @horizon/app-ui

React 19 + Vite + TypeScript UI of the HorizonMods desktop launcher. The Tauri 2 shell loads it and implements the IPC in `src/ipc/contract.ts`.

```sh
# requires pnpm 12.25.1 (see packageManager in package.json)
pnpm install
pnpm --filter @horizon/app-ui dev        # http://localhost:1420, runs on MockBackend with demo data
pnpm --filter @horizon/app-ui test       # vitest + testing-library
pnpm --filter @horizon/app-ui typecheck
pnpm --filter @horizon/app-ui build      # dist/ for Tauri
```

Outside Tauri the app uses `MockBackend` (in memory, with timers that advance transfers and Workshop reviews).

```
src/ipc/    contract.ts (Backend interface), mock.ts, tauri.ts (invoke map), index.ts (picks one)
src/state/  zustand store, one per backend
src/lib/    pure logic: sequence/clash/auto-sort, status helpers
src/components/  Shell (nav, toasts, banner), Palette, ModPanel, ui primitives
src/screens/     one file per route
```

Screens, state and the full command list: [docs.md](docs.md). Tokens come from `@horizon/ui/tokens.css` (shared submodule).

Names of mods and loadouts can be one long word: where one stands beside buttons or in a window, the sheet lets it break (`overflow-wrap: anywhere`, and `break-word` in the details panel and in dialogs). The smallest space is a 960x600 window with 115 % text, about 834x521 CSS pixels.
