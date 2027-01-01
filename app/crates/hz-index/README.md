# hz-index

Verification and use of the signed mod index: which releases moderators approved, the hashes of their archives and
files, and what was revoked. The index is built and signed by a GitHub Actions workflow in the public index repo; the
gateway only serves the signed bytes (`GET /v1/index`).

## Signing contract
Two envelopes around the same payload (`index`, which must say `"kind": "horizon.index"`):
- **Production, keyless:** `{ "index": {...}, "bundle": <Sigstore bundle> }`, a message signature over the canonical JSON
  of `index`. Accepted only when the bundle verifies against Sigstore's trusted root (certificate chain, certificate
  transparency, Rekor inclusion proof) and the signer is exactly the pinned one (`keyless::KeylessPolicy::production`):
  - identity `https://github.com/Mod-Launcher-Horizon/horizonmods6-index/.github/workflows/sign-index.yml@refs/heads/main`
  - issuer `https://token.actions.githubusercontent.com`
  - the organisation's numeric id, and the repository's once it exists (`INDEX_REPO_ID`, to fill in)
  - ref `refs/heads/main`, a GitHub-hosted runner, and the trigger `workflow_dispatch` or `schedule`

  A signature proves which workflow signed, not that anyone approved: branch protection on the index repository's
  `main` is what makes that workflow trustworthy.
- **Development and tests:** `{ index, keyId, signature }`, ed25519 with a key from `keys.rs`. The table is empty in
  release builds, so release builds accept keyless signatures only. The one exception is the cargo feature
  `dev-index-key`, for the SDK's test launchers: `hz-app` compiles with it only under an `app.horizonmods.sdk.*`
  identifier. `tests/golden-index.json` is signed with the
  public dev seed (32 bytes of 0x49); the index repository's signer must reproduce it.

**Sigstore's trusted root** (`trust`, feature `tuf`): refreshed through Sigstore's TUF repository at start, hourly, and
once more when a signature fails to verify (a key rotation), then cached in the app data folder. The root built into
the crate is the starting point and the last resort. TUF checks Sigstore's own signatures, so neither the network nor
the gateway can slip in another certificate authority.

On Windows, `aws-lc-sys` (the crypto behind `sigstore-verify`) is built with its prebuilt objects
(`AWS_LC_SYS_PREBUILT_NASM=1` in `.cargo/config.toml`), so NASM is not needed.

## Public API
- `IndexVerifier::{new, embedded, with_keyless, set_keyless}.verify(raw) -> Index`: signature (keyless or ed25519), kind,
  schema 1, UTC timestamps with `expiresAt` after `issuedAt`, lowercase sha256 hashes, and `files` sorted by path.
- `Index::{find, latest, is_revoked, by_archive, revoked_among}`: lookups. A revoked mod revokes every release; revoked
  releases stay in the index for good, so a launcher that was offline still finds them.
- `store` / `load`: disk cache. `store` refuses a lower `seq` than any seen, or the same `seq` with different content
  (rollback). `load` re-verifies and returns `Fresh`, `Stale` (no refresh for 24 h, informational) or `Expired` (past
  `expiresAt`: installed mods keep working, new installs and updates are blocked).
- `check_files(root, files)`: after extraction, every file must be listed with the same size and sha256, and every listed
  file must be present.

## In the app (`app/src-tauri/src/core/index.rs`)
- Fetched at start, every hour, and before every modded launch unless the cached copy is under a minute old
  (`index_refresh_before_launch`), cached in `index.json` in the app data folder. An emergency revocation therefore
  reaches a player's next launch, not their next hourly refresh; a failed fetch never blocks the launch.
- In use once a verified copy is cached; before that (no keys in this build, or never fetched) everything works as before.
- Installs: the release must be in the index (not revoked, not withdrawn); the download ticket must name the reviewed
  archive (sha256 and size), and after staging every file must match (`check_files`). The newest install is the index's.
- Updates come from the index only.
- Revoked releases that are installed are switched off and cannot be switched on again; a revoked file is not installed.
- A file installed from disk counts as reviewed when its archive hash is the reviewed one.
- Before a launch, the DLLs, ASI plugins and programs of reviewed releases are hashed again; the launch preview warns about
  switched-on mods with native code that is not a reviewed release. A file that cannot be read is waited for (5 seconds) and then
  named; only one that was read and differs, or is gone, makes the Garage offer Repair, until a later check finds it right again.
- An expired index pauses installs and updates (a banner says so), never launches.
