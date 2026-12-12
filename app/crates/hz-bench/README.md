# hz-bench

Test-only helpers (they `expect` on setup failures by design): `TempGame` (game/state/staging dirs and a
snapshot of every file and directory for byte-exact comparisons), `FakeClock` (kernel `Clock`), and
`PackFolder` (builds a pack as a folder or a `.hzpack`, plus raw entries for hostile-archive tests).
Depend on it from `[dev-dependencies]` only.
