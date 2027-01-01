use crate::{ApplyError, Fs, IoContext, Result, SafePath};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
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
    /// `real`: where `game_root` led to then. Different when it is, or is in, a link, a junction or a drive letter of its own.
    Begin {
        id: String,
        ts: i64,
        game_root: PathBuf,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        real: Option<PathBuf>,
        mods: Vec<ModRef>,
    },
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

/// The Ledger while it is written to. The file stays open for a whole apply: opening it anew for each record takes longer than
/// placing the files does.
pub struct Writer<'a> {
    fs: &'a dyn Fs,
    path: &'a Path,
    /// `None` before the first record, and after one that could not be written.
    file: Option<File>,
}

impl<'a> Writer<'a> {
    pub fn new(fs: &'a dyn Fs, path: &'a Path) -> Self {
        Self { fs, path, file: None }
    }

    /// With `durable` the record is on disk when this returns.
    pub fn append(&mut self, rec: &Record, durable: bool) -> Result<()> {
        let line = serde_json::to_string(rec).map_err(|e| ApplyError::Invalid(e.to_string()))?;
        let mut write = || {
            let mut file = self.file.take().map_or_else(|| open(self.path), Ok)?;
            self.fs.append_line(&mut file, &line, durable)?;
            self.file = Some(file);
            Ok(())
        };
        write().ctx(|| format!("append to ledger {}", self.path.display()))
    }
}

/// Opens the Ledger to add to it. A crash or a failed write can leave a torn last line; it never took effect, so it is cut off.
fn open(path: &Path) -> std::io::Result<File> {
    let mut f = File::options().create(true).read(true).append(true).open(path)?;
    let len = f.metadata()?.len();
    if len > 0 {
        f.seek(SeekFrom::End(-1))?;
        let mut last = [0u8; 1];
        f.read_exact(&mut last)?;
        if last[0] != b'\n' {
            let mut bytes = Vec::new();
            f.seek(SeekFrom::Start(0))?;
            f.read_to_end(&mut bytes)?;
            let keep = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |i| i as u64 + 1);
            File::options().write(true).open(path)?.set_len(keep)?;
        }
    }
    Ok(f)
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
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => return Err(ApplyError::Io { what: format!("read ledger {}", path.display()), source }),
    };
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let mut out = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        match serde_json::from_str::<Record>(line) {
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

    fn append(fs: &dyn Fs, path: &Path, rec: &Record, durable: bool) -> Result<()> {
        Writer::new(fs, path).append(rec, durable)
    }

    #[test]
    fn the_ledger_is_opened_once_and_anew_only_after_a_record_that_could_not_be_written() {
        struct FullDisk(std::sync::atomic::AtomicBool);
        impl Fs for FullDisk {
            fn create_dir(&self, _: &Path) -> std::io::Result<()> { unreachable!() }
            fn remove_dir(&self, _: &Path) -> std::io::Result<()> { unreachable!() }
            fn rename(&self, _: &Path, _: &Path) -> std::io::Result<()> { unreachable!() }
            fn hard_link(&self, _: &Path, _: &Path) -> std::io::Result<()> { unreachable!() }
            fn copy(&self, _: &Path, _: &Path) -> std::io::Result<()> { unreachable!() }
            fn remove_file(&self, _: &Path) -> std::io::Result<()> { unreachable!() }
            fn append_line(&self, ledger: &mut File, line: &str, durable: bool) -> std::io::Result<()> {
                if self.0.swap(false, std::sync::atomic::Ordering::SeqCst) {
                    std::io::Write::write_all(ledger, &line.as_bytes()[..line.len() / 2])?;
                    return Err(std::io::Error::other("full"));
                }
                RealFs.append_line(ledger, line, durable)
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let (p, moved) = (path_in(dir.path()), dir.path().join("moved"));
        let fs = FullDisk(false.into());
        let mut w = Writer::new(&fs, &p);
        w.append(&Record::Mkdir { path: sp("a") }, true).unwrap();
        std::fs::rename(&p, &moved).unwrap();
        w.append(&Record::Mkdir { path: sp("b") }, false).unwrap();
        assert!(!p.exists(), "the same open file");
        assert_eq!(read(&moved).unwrap().len(), 2);
        std::fs::rename(&moved, &p).unwrap();

        fs.0.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(w.append(&Record::Mkdir { path: sp("c") }, true).is_err());
        assert_eq!(read(&p).unwrap().len(), 2);
        w.append(&Record::Mkdir { path: sp("d") }, true).unwrap();
        assert_eq!(read(&p).unwrap(), ["a", "b", "d"].map(|d| Record::Mkdir { path: sp(d) }), "nothing is added to half a line");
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
