//! The app's folders under one data root, and the checks every UI-supplied path must pass.
use crate::error::{invalid, not_found};
use hz_kernel::AppError;
use std::path::{Path, PathBuf};

pub struct Dirs {
    pub root: PathBuf,
    pub db: PathBuf,
    pub atlas: PathBuf,
    /// The last verified signed mod index (hz-index), with the highest seq seen.
    pub index: PathBuf,
    /// Sigstore's trusted root, kept current through its TUF repository (hz-index `trust`).
    pub sigstore: PathBuf,
    /// Holds the Ledger and the install lock; the emergency reset reads nothing else.
    pub state: PathBuf,
    pub staging: PathBuf,
    pub downloads: PathBuf,
    pub builds: PathBuf,
    /// Repositories cloned by the Workshop import; each one is replaced on the next import.
    pub imports: PathBuf,
}

impl Dirs {
    pub fn create(root: &Path) -> Result<Self, AppError> {
        let d = Self {
            root: root.to_path_buf(),
            db: root.join("vault.db"),
            atlas: root.join("atlas.json"),
            index: root.join("index.json"),
            sigstore: root.join("sigstore"),
            state: root.join("state"),
            staging: root.join("staging"),
            downloads: root.join("downloads"),
            builds: root.join("builds"),
            imports: root.join("imports"),
        };
        for dir in [&d.root, &d.state, &d.staging, &d.downloads, &d.builds, &d.imports] {
            std::fs::create_dir_all(dir)?;
        }
        // vault.db holds the sign-in, and only Windows encrypts it: elsewhere no other user of the computer may look inside
        #[cfg(unix)]
        std::fs::set_permissions(&d.root, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
        Ok(d)
    }
}

/// An existing regular file named `*.<ext>`; symlinks are resolved first so the check sees the real target.
pub fn existing_file(raw: &str, ext: &str) -> Result<PathBuf, AppError> {
    let p = Path::new(raw).canonicalize().map_err(|_| not_found(format!("File not found: {raw}")))?;
    let ok_ext = p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext));
    if !p.is_file() || !ok_ext {
        return Err(invalid(format!("Pick a .{ext} file.")));
    }
    Ok(p)
}

pub fn existing_dir(raw: &str) -> Result<PathBuf, AppError> {
    let p = Path::new(raw).canonicalize().map_err(|_| not_found(format!("Folder not found: {raw}")))?;
    if p.is_dir() { Ok(p) } else { Err(invalid("Pick a folder.")) }
}

/// A file to be created: its folder must exist, the name must end in `.<ext>`, and it must not be a folder.
pub fn new_file(raw: &str, ext: &str) -> Result<PathBuf, AppError> {
    let p = Path::new(raw);
    let name = p.file_name().ok_or_else(|| invalid("Choose a file name."))?;
    let parent = p.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let parent = parent.canonicalize().map_err(|_| not_found("The folder for that file does not exist."))?;
    let out = parent.join(name);
    if !out.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) || out.is_dir() {
        return Err(invalid(format!("The file name must end in .{ext}.")));
    }
    Ok(out)
}

/// Writes through a temp file so a crash never leaves a half-written file under the real name.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    let tmp = path.with_extension("tmp-write");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn only_the_person_can_open_the_data_folder() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("data");
        std::fs::create_dir(&root).unwrap(); // one an older version left open to everyone
        std::fs::set_permissions(&root, PermissionsExt::from_mode(0o755)).unwrap();
        Dirs::create(&root).unwrap();
        assert_eq!(root.metadata().unwrap().permissions().mode() & 0o777, 0o700);
    }

    #[test]
    fn file_checks() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join("a.hzpack");
        std::fs::write(&f, b"x").unwrap();
        assert!(existing_file(f.to_str().unwrap(), "hzpack").is_ok());
        assert!(existing_file(f.to_str().unwrap(), "zip").is_err());
        assert!(existing_file(t.path().to_str().unwrap(), "hzpack").is_err());
        assert!(existing_file(t.path().join("none.hzpack").to_str().unwrap(), "hzpack").is_err());
    }

    #[test]
    fn new_file_requires_existing_parent_and_extension() {
        let t = tempfile::tempdir().unwrap();
        assert!(new_file(t.path().join("x.hzloadout").to_str().unwrap(), "hzloadout").is_ok());
        assert!(new_file(t.path().join("x.txt").to_str().unwrap(), "hzloadout").is_err());
        assert!(new_file(t.path().join("nope").join("x.hzloadout").to_str().unwrap(), "hzloadout").is_err());
    }

    #[test]
    fn atomic_write_replaces() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join("a.json");
        write_atomic(&f, b"1").unwrap();
        write_atomic(&f, b"2").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"2");
        assert!(!t.path().join("a.tmp-write").exists());
    }
}
