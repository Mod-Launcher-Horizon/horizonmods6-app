use std::fs::{self, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// Every filesystem mutation the deployer performs. Tests substitute a faulty implementation to
/// simulate crashes, failing links and cross-volume copies; reads go straight to `std::fs`.
pub trait Fs: Send + Sync {
    fn create_dir(&self, path: &Path) -> io::Result<()>;
    fn remove_dir(&self, path: &Path) -> io::Result<()>;
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    fn hard_link(&self, from: &Path, to: &Path) -> io::Result<()>;
    fn copy(&self, from: &Path, to: &Path) -> io::Result<()>;
    fn remove_file(&self, path: &Path) -> io::Result<()>;
    /// Appends one line to the ledger; with `durable` the data is on disk when this returns.
    fn append_line(&self, path: &Path, line: &str, durable: bool) -> io::Result<()>;
}

pub struct RealFs;

impl Fs for RealFs {
    fn create_dir(&self, path: &Path) -> io::Result<()> {
        fs::create_dir(path)
    }
    fn remove_dir(&self, path: &Path) -> io::Result<()> {
        fs::remove_dir(path)
    }
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)
    }
    fn hard_link(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::hard_link(from, to)
    }
    fn copy(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::copy(from, to)?;
        OpenOptions::new().write(true).open(to)?.sync_all()
    }
    fn remove_file(&self, path: &Path) -> io::Result<()> {
        fs::remove_file(path)
    }
    fn append_line(&self, path: &Path, line: &str, durable: bool) -> io::Result<()> {
        let mut f = OpenOptions::new().create(true).read(true).append(true).open(path)?;
        // A crash can leave a torn last line; it never took effect, so cut it off before appending.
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
                OpenOptions::new().write(true).open(path)?.set_len(keep)?;
            }
        }
        f.write_all(line.as_bytes())?;
        f.write_all(b"\n")?;
        if durable {
            f.sync_all()?;
        }
        Ok(())
    }
}
