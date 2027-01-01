# hz-kernel

Shared primitives for the HorizonMods core crates.

## Public API
- `AppError { code: ErrorCode, message, context }` - the error that crosses crate/IPC boundaries; `ErrorCode` is a stable snake_case enum.
- `io_message` (a file-system error in English) and `when_free` (tries again for five seconds while another program holds a new file).
- `Progress`, `CancelToken` (shared atomic flag), `EventSink` (progress + log sink implemented by the shell), `Clock`/`SystemClock`.
- `graph`:
  - `parse_range` - npm-style ranges (`>=1 <2`, `*`, empty) to `semver::VersionReq`; `||` is unsupported.
  - `resolve(roots, catalog) -> Plan { order, clashes }` or `GraphError::{Missing, Unsatisfiable, Cycle}`; dependencies precede dependents.
  - `find_clashes` - pairs where one present pack lists another present pack in `clashes`.
  - `sequence(items)` - stable topological sort; free items keep the user's order; cycles are reported with the path.

## Decisions
- Resolution is greedy (highest satisfying version, no backtracking). A later range that rejects an earlier pick is reported as `Unsatisfiable`.
- Clashes are reported in the plan, not as errors, so the UI can explain and let the user decide.
- Why Windows does not start a program (it wants an administrator, the file is damaged, a rule of the PC forbids it) and a drive or network folder that is gone have words of their own in `io_message`, with what to do about it.
