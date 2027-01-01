use hz_kernel::when_free;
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

/// Takes the read-only mark off a file and returns it, so that it can be put back. `None` when there is no such file or mark.
#[cfg(windows)]
fn unmark(path: &Path) -> io::Result<Option<fs::Permissions>> {
    let Some(marked) = fs::symlink_metadata(path).ok().filter(|m| m.is_file() && m.permissions().readonly()).map(|m| m.permissions()) else { return Ok(None) };
    let mut writable = marked.clone();
    #[allow(clippy::permissions_set_readonly_false)] // Windows only: there it is nothing but the mark
    writable.set_readonly(false);
    fs::set_permissions(path, writable)?;
    Ok(Some(marked))
}

/// Waits until the file is on disk. Windows only does that through a writable handle, and a copy of a read-only file is
/// read-only itself, so the mark is taken off for that moment.
#[cfg(windows)]
fn flush(path: &Path) -> io::Result<()> {
    let marked = unmark(path)?;
    let flushed = OpenOptions::new().write(true).open(path).and_then(|f| f.sync_all());
    if let Some(marked) = marked {
        fs::set_permissions(path, marked)?;
    }
    flushed
}

#[cfg(not(windows))]
fn flush(path: &Path) -> io::Result<()> {
    fs::File::open(path)?.sync_all()
}

/// Files of the game and of mods are looked at by virus scanners, backup and sync programs, which let go again by themselves: what
/// moves, removes or copies a file waits for that.
impl Fs for RealFs {
    fn create_dir(&self, path: &Path) -> io::Result<()> {
        fs::create_dir(path)
    }
    fn remove_dir(&self, path: &Path) -> io::Result<()> {
        fs::remove_dir(path)
    }
    #[cfg(windows)]
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        // Windows does not replace a read-only file
        let marked = unmark(to)?;
        when_free(|| fs::rename(from, to)).inspect_err(|_| {
            if let Some(marked) = marked {
                let _ = fs::set_permissions(to, marked);
            }
        })
    }
    #[cfg(not(windows))]
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)
    }
    fn hard_link(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::hard_link(from, to)
    }
    fn copy(&self, from: &Path, to: &Path) -> io::Result<()> {
        // a read-only copy that an interrupted try left behind
        if fs::symlink_metadata(to).is_ok_and(|m| m.is_file() && m.permissions().readonly()) {
            fs::remove_file(to)?;
        }
        when_free(|| fs::copy(from, to))?;
        when_free(|| flush(to))
    }
    fn remove_file(&self, path: &Path) -> io::Result<()> {
        when_free(|| fs::remove_file(path))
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

/// Makes `link` (which must not exist yet) a directory junction to the folder `target`, with FSCTL_SET_REPARSE_POINT directly:
/// no shell reads either path, so `&`, `^`, `|`, `%` and the like in a folder name are just characters. Needs no administrator
/// rights. A junction points at a folder on a local drive, so `target` is made absolute and must be `X:\...`.
#[cfg(windows)]
pub fn make_junction(link: &Path, target: &Path) -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::IO::DeviceIoControl;
    const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
    const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const MAX_REPARSE_BYTES: usize = 16 * 1024;

    let bad = |why: &str| io::Error::new(io::ErrorKind::InvalidInput, format!("cannot link to {}: {why}", target.display()));
    let full = std::path::absolute(target)?;
    let text = full.to_str().ok_or_else(|| bad("the path is not valid text"))?.replace('/', "\\");
    let plain = text.strip_prefix(r"\\?\").unwrap_or(&text);
    let b = plain.as_bytes();
    if !(b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\') {
        return Err(bad("a junction can only point at a folder on a local drive"));
    }
    // REPARSE_DATA_BUFFER for a mount point: the NT path (\??\X:\...), then the path as shown, each ending in a NUL
    let subst: Vec<u16> = format!(r"\??\{plain}").encode_utf16().collect();
    let print: Vec<u16> = plain.encode_utf16().collect();
    let (subst_len, print_len) = (subst.len() * 2, print.len() * 2);
    let data_len = 8 + subst_len + 2 + print_len + 2;
    if 8 + data_len > MAX_REPARSE_BYTES {
        return Err(bad("the path is too long"));
    }
    let word = |n: usize| (n as u16).to_le_bytes();
    let mut buf = Vec::with_capacity(8 + data_len);
    buf.extend(IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
    buf.extend(word(data_len));
    buf.extend(word(0)); // reserved
    buf.extend(word(0)); // substitute name offset
    buf.extend(word(subst_len));
    buf.extend(word(subst_len + 2)); // print name offset
    buf.extend(word(print_len));
    for unit in subst.iter().chain(&[0]).chain(&print).chain(&[0]) {
        buf.extend(unit.to_le_bytes());
    }

    fn set_reparse(link: &Path, buf: &[u8]) -> io::Result<()> {
        let dir = OpenOptions::new().write(true).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS).open(link)?;
        let mut returned = 0u32;
        // SAFETY: the handle stays open for the call, and `buf` is a whole REPARSE_DATA_BUFFER of `buf.len()` bytes.
        unsafe { DeviceIoControl(HANDLE(dir.as_raw_handle()), FSCTL_SET_REPARSE_POINT, Some(buf.as_ptr().cast()), buf.len() as u32, None, 0, Some(&raw mut returned), None)? };
        Ok(())
    }
    fs::create_dir(link)?;
    let made = set_reparse(link, &buf);
    if made.is_err() {
        // an empty folder left where the link should be would look like a port with no files
        let _ = fs::remove_dir(link);
    }
    made
}

#[cfg(all(test, windows))]
mod junction_tests {
    use super::make_junction;

    #[test]
    fn a_junction_leads_to_its_target_and_goes_without_touching_it() {
        let t = tempfile::tempdir().unwrap();
        // characters cmd would read as commands are just part of the names
        let target = t.path().join("saves & 100% ^done");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("slot1.sav"), b"story").unwrap();
        let link = t.path().join("port %PATH% & echo").join("data");
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        make_junction(&link, &target).unwrap();
        assert_eq!(std::fs::read(link.join("slot1.sav")).unwrap(), b"story");
        assert!(std::fs::read_link(&link).is_ok(), "a link, not a copy");
        assert_eq!(std::fs::canonicalize(&link).unwrap(), std::fs::canonicalize(&target).unwrap());
        std::fs::remove_dir(&link).unwrap();
        assert!(!link.exists() && target.join("slot1.sav").is_file(), "removing the link leaves the saves");

        // a link that is already there, or a target that is not on a local drive, is refused and leaves nothing behind
        std::fs::create_dir(&link).unwrap();
        assert!(make_junction(&link, &target).is_err());
        std::fs::remove_dir(&link).unwrap();
        assert!(make_junction(&link, std::path::Path::new(r"\\server\share\saves")).is_err());
        assert!(!link.exists());
    }
}
