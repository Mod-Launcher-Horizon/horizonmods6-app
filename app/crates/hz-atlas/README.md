# hz-atlas

Verification and use of the signed Atlas (table of known game builds).

## Signing contract
`signature` = base64 ed25519 signature over the UTF-8 bytes of the canonical JSON of the `atlas` object
(keys sorted at every level, no whitespace, arrays keep order). `keyId` selects a key from the embedded table (`keys.rs`).
`canon::canonical_json` sorts keys itself, so it does not depend on serde_json feature flags.

## Public API
- `Verifier::{new, embedded}.verify(raw_json) -> Atlas` - typed errors (`ErrorCode::Signature` for bad/unknown key, tampering; `Invalid`; `Unsupported` for other schema/game). The signature is checked on the raw `atlas` value, before typing, so unknown fields stay covered.
- `identify(atlas, exe_version, exe_sha256) -> Option<&AtlasBuild>` - version match; if the Atlas records a hash it must match too.
- `compare_builds(installed, pack_targets) -> Compat` (`Compatible | NeedsUpdate | Incompatible | Unknown`); versions compare numerically, missing parts are zero. The app's screens compare the same way (`app/ui/src/lib/builds.ts`), and so does the gateway.
- `store` / `load` - disk cache; `store` verifies before writing, `load` re-verifies. `Freshness::Stale` after 24 h, but stale data is still returned so the app works offline.

## Decisions
- `keys::DEV_KEY_ID` is a DEV key whose seed is public (tests); release builds must replace the table.
