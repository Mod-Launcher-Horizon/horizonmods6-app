# hz-pack

The `.hzpack` format: manifest validation, safe reading/extraction, deterministic building.

## Public API
- `validate(&serde_json::Value) -> Result<PackManifest, Vec<PackIssue>>` - same issue codes as `contracts/src/pack.ts` (`schema`, `blurb_credit`, `self_need`, `self_clash`, `need_clash`, `dup_src`, `entry_unplaced`, `bad_default`, `dup_tunable`, `plugin_entry`). Schema issues stop before semantic ones, like the TS twin.
- `SafePath` / `is_safe_rel_path` - no `..`, empty segments, drive letters, backslashes, NUL, leading `/`. An entry's path has at most 1024 bytes and 64 folders, as on the server (`hz_kernel::entry_path`), when building and when unpacking, and no name in it or in a `dest` is longer than 255 letters.
- `read_manifest`, `extract(reader, dest, &Limits, &CancelToken)` - rejects zip-slip, symlinks, duplicates, too many files, too large, high compression ratio (entries >= 64 KiB), and caps the bytes actually read in case headers lie.
- `build_pack(folder) -> Vec<u8>` - validates `pack.json`, sorted entries, fixed timestamp/permissions/level, so builds are byte-reproducible.
- `hash::{sha256_hex, sha256_reader, sha256_file}`.

## Decisions
- Range syntax is checked with `hz_kernel::graph::parse_range` (npm-style subset; no `||`).
- `tests/fixtures.rs` runs `shared/fixtures/packs/{valid,invalid}`; each invalid file must produce its `_expect` code.
