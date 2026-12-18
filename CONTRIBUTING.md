# Contributing

Thanks for helping. This is a small project, so a few plain rules keep it easy to review.

## Before you start

- Open an issue first for anything bigger than a small fix, so we agree on the direction.
- This is a clean-room project. Do not copy code, assets, names or logos from Rockstar Games, Take-Two Interactive or other mod managers, and do not paste code you cannot license under MIT. Inspiration is fine, copying is not.
- Everything users see is **English only**: the UI, mod titles, descriptions and changelogs.

## Set up and check

```sh
git clone --recurse-submodules https://github.com/Mod-Launcher-Horizon/horizonmods6-app.git
pnpm install
pnpm test && pnpm typecheck
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
pnpm run check:licences
cargo deny check licenses sources   # cargo install cargo-deny
```

A pull request must pass all of these. CI runs the same checks. The two licence checks keep copyleft licences (GPL, LGPL, AGPL) out of the launcher, which is MIT: a dependency with a licence not on the list in `scripts/check-licences.mjs` or `deny.toml` fails until someone confirms it is compatible and adds it.

## Pull requests

- Branch from `main` and open a pull request. Nobody pushes to `main` directly.
- Keep one change per pull request, with tests for new logic. A change to a command in `app/src-tauri` also needs its row in `app/ui/docs.md`, and a test checks that.
- Describe what changed and why in a few lines. Mention anything you did not test.
- By contributing you agree your work is released under the [MIT licence](LICENSE).

## Reporting bugs

Say what you did, what you expected, what happened, and your Windows and app version. Never paste tokens, passwords or save files.

Security problems do not go in public issues. See [SECURITY.md](SECURITY.md).
