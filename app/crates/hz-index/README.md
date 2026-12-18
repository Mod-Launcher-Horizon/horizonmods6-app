# hz-index

Verification and use of the signed mod index: which releases moderators approved, the hashes of their archives and
files, and what was revoked. The index is built and signed by a GitHub Actions workflow in the public index repo; the
gateway only serves the signed bytes (`GET /v1/index`).

## Signing contract
The same envelope as the Atlas (`hz_atlas::Verifier::verify_envelope`): `{ "index": {...}, "keyId", "signature" }`, an
ed25519 signature over the canonical JSON of `index`. Two things keep it apart from the Atlas:
- a **separate key table** (`keys.rs`): Atlas keys never verify an index, and index keys never verify an Atlas;
- the payload must say `"kind": "horizon.index"`.

`tests/golden-index.json` is signed with the public dev seed (32 bytes of 0x49). The workflow's TypeScript signer must
produce the same signature for the same payload; regenerate it with `HZ_WRITE_GOLDEN=1 cargo test -p hz-index write_golden`.

## Public API
- `IndexVerifier::{new, embedded}.verify(raw) -> Index`: signature, kind, schema 1, UTC timestamps with `expiresAt` after
  `issuedAt`, lowercase sha256 hashes, and `files` sorted by path. `enabled()` is false when no key is built in (release
  builds until the production key exists): callers then keep today's behaviour.
- `Index::{find, latest, is_revoked, by_archive, revoked_among}`: lookups. A revoked mod revokes every release; revoked
  releases stay in the index for good, so a launcher that was offline still finds them.
- `store` / `load`: disk cache. `store` refuses a lower `seq` than any seen, or the same `seq` with different content
  (rollback). `load` re-verifies and returns `Fresh`, `Stale` (no refresh for 24 h, informational) or `Expired` (past
  `expiresAt`: installed mods keep working, new installs and updates are blocked).
- `check_files(root, files)`: after extraction, every file must be listed with the same size and sha256, and every listed
  file must be present.

## Not wired yet
The app does not fetch or use the index until the gateway serves `/v1/index` and a production key exists. Then:
installs and updates take `rev`, `size` and `sha256` from the index, check `files` after staging, refresh on start and
every 6 hours, disable revoked releases, and match sideloaded files by archive hash.
