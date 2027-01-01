use crate::{ApplyError, Fs, IoContext, Result, SafePath};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const LEDGER_FILE: &str = "ledger.jsonl";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModRef {
    pub ident: String,
    pub rev: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    Link,
    Copy,
}

/// One line of the Ledger. "Intent" records (`Mkdir`, `Backup`, `Place`) are fsynced before the
/// matching filesystem change; undoing them is idempotent and decided from what is on disk.
/// All paths are relative to `Begin::game_root` and re-validated when read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Record {
    Begin { id: String, ts: i64, game_root: PathBuf, mods: Vec<ModRef> },
    Mkdir { path: SafePath },
    Backup { dest: SafePath, backup: SafePath, size: u64 },
    Place { dest: SafePath },
    Placed { dest: SafePath, src: PathBuf, method: Method, size: u64, mtime_ms: i64 },
    Commit { ts: i64, files: usize },
    ResetBegin { ts: i64 },
}

pub fn path_in(state_dir: &Path) -> PathBuf {
    state_dir.join(LEDGER_FILE)
}

pub fn append(fs: &dyn Fs, path: &Path, rec: &Record, durable: bool) -> Result<()> {
    let line = serde_json::to_string(rec).map_err(|e| ApplyError::Invalid(e.to_string()))?;
    fs.append_line(path, &line, durable).ctx(|| format!("append to ledger {}", path.display()))
}

/// Replaces the whole ledger at once (the old one stays until the new one is on disk).
pub fn rewrite(path: &Path, records: &[Record]) -> Result<()> {
    let mut text = String::new();
    for r in records {
        text.push_str(&serde_json::to_string(r).map_err(|e| ApplyError::Invalid(e.to_string()))?);
        text.push('\n');
    }
    let tmp = path.with_extension("jsonl.tmp");
    let write = || -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        std::io::Write::write_all(&mut f, text.as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    };
    write().ctx(|| format!("rewrite ledger {}", path.display()))
}

/// Reads all records. A torn final line (crash mid-write) is ignored: its change never started.
/// Garbage anywhere else is an error, because dropping a `Backup` record could lose a user's file.
pub fn read(path: &Path) -> Result<Vec<Record>> {
    // bytes, not text: a line can be torn in the middle of a letter
    let bytes = match std::fs::read(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => return Err(ApplyError::Io { what: format!("read ledger {}", path.display()), source }),
    };
    let lines: Vec<&[u8]> = bytes.split(|b| *b == b'\n').filter(|l| !l.trim_ascii().is_empty()).collect();
    let mut out = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        match serde_json::from_slice::<Record>(line) {
            Ok(r) => out.push(r),
            Err(_) if i + 1 == lines.len() => {}
            Err(e) => return Err(ApplyError::LedgerCorrupt(format!("line {}: {e}", i + 1))),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RealFs;

    fn sp(s: &str) -> SafePath {
        SafePath::parse(s).unwrap()
    }

    #[test]
    fn roundtrip_and_torn_tail() {
        let dir = tempfile::tempdir().unwrap();
        let p = path_in(dir.path());
        append(&RealFs, &p, &Record::Mkdir { path: sp("a") }, true).unwrap();
        append(&RealFs, &p, &Record::Place { dest: sp("a/b") }, true).unwrap();
        assert_eq!(read(&p).unwrap().len(), 2);

        // simulate a crash in the middle of writing the next record
        let mut text = std::fs::read_to_string(&p).unwrap();
        text.push_str("{\"t\":\"place\",\"des");
        std::fs::write(&p, text).unwrap();
        assert_eq!(read(&p).unwrap().len(), 2);

        // the next append drops the torn fragment, so the file stays fully readable
        append(&RealFs, &p, &Record::Mkdir { path: sp("c") }, true).unwrap();
        assert_eq!(read(&p).unwrap().len(), 3);
    }

    #[test]
    fn a_line_torn_in_the_middle_of_a_letter_is_dropped_like_any_other() {
        let dir = tempfile::tempdir().unwrap();
        let p = path_in(dir.path());
        append(&RealFs, &p, &Record::Mkdir { path: sp("a") }, true).unwrap();
        append(&RealFs, &p, &Record::Mkdir { path: sp("\u{fc}") }, true).unwrap();
        let bytes = std::fs::read(&p).unwrap();
        let inside = bytes.iter().rposition(|b| *b == 0xC3).unwrap() + 1;
        std::fs::write(&p, &bytes[..inside]).unwrap();
        assert_eq!(read(&p).unwrap(), [Record::Mkdir { path: sp("a") }]);
        append(&RealFs, &p, &Record::Mkdir { path: sp("c") }, true).unwrap();
        assert_eq!(read(&p).unwrap().len(), 2);

        // anywhere else such bytes are damage, not a torn end
        std::fs::write(&p, [&bytes[..inside], b"\n{\"t\":\"mkdir\",\"path\":\"c\"}\n"].concat()).unwrap();
        assert!(matches!(read(&p), Err(ApplyError::LedgerCorrupt(_))));
    }

    #[test]
    fn unsafe_paths_in_ledger_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let p = path_in(dir.path());
        std::fs::write(&p, "{\"t\":\"place\",\"dest\":\"../evil\"}\n{\"t\":\"commit\",\"ts\":1,\"files\":0}\n").unwrap();
        assert!(matches!(read(&p), Err(ApplyError::LedgerCorrupt(_))));
    }

    #[test]
    fn missing_file_is_empty() {
        assert!(read(Path::new("definitely/not/here.jsonl")).unwrap().is_empty());
    }
}
