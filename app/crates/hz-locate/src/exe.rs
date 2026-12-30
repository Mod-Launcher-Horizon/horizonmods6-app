use hz_kernel::{AppError, ErrorCode};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExeIdentity {
    /// Dotted file version, e.g. "1.0.2.1".
    pub version: String,
    pub sha256: String,
}

/// Reads the game's version and the exe's hash; feed both to `hz_atlas::identify`. The console build's exe carries no version
/// of its own: there it is the package version written next to it.
pub fn identify_exe(path: &Path) -> Result<ExeIdentity, AppError> {
    let version = file_version(path).or_else(|e| path.parent().and_then(package_version).ok_or(e))?;
    Ok(ExeIdentity { version, sha256: hz_pack::hash::sha256_file(path)? })
}

/// `Version` of the `<Identity>` element in the Xbox package's manifest.
fn package_version(dir: &Path) -> Option<String> {
    use std::io::Read;
    ["MicrosoftGame.Config", "appxmanifest.xml"].iter().find_map(|name| {
        let mut text = String::new();
        std::fs::File::open(dir.join(name)).ok()?.take(256 * 1024).read_to_string(&mut text).ok()?;
        let tag = text.split_once("<Identity")?.1.split_once('>')?.0;
        let value = tag.split_whitespace().find_map(|a| a.strip_prefix("Version=\""))?.split('"').next()?;
        let parts: Vec<&str> = value.split('.').collect();
        (parts.len() == 4 && parts.iter().all(|p| p.parse::<u16>().is_ok())).then(|| value.to_owned())
    })
}

#[cfg(windows)]
fn file_version(path: &Path) -> Result<String, AppError> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW};
    use windows::core::{PCWSTR, w};

    let none = || AppError::new(ErrorCode::Invalid, "executable has no version resource").with("path", path.display());
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: `wide` is NUL-terminated and outlives the calls; `data` is sized by the size query and
    // the fixed-info pointer returned by VerQueryValueW points inside `data`, which is still alive when read.
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(wide.as_ptr()), None);
        if size == 0 {
            return Err(none());
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(PCWSTR(wide.as_ptr()), None, size, data.as_mut_ptr().cast::<c_void>()).map_err(|_| none())?;
        let mut ptr: *mut c_void = std::ptr::null_mut();
        let mut len = 0u32;
        if !VerQueryValueW(data.as_ptr().cast::<c_void>(), w!("\\"), &mut ptr, &mut len).as_bool()
            || ptr.is_null()
            || (len as usize) < size_of::<VS_FIXEDFILEINFO>()
        {
            return Err(none());
        }
        let info = std::ptr::read_unaligned(ptr.cast::<VS_FIXEDFILEINFO>());
        Ok(format!(
            "{}.{}.{}.{}",
            info.dwFileVersionMS >> 16,
            info.dwFileVersionMS & 0xffff,
            info.dwFileVersionLS >> 16,
            info.dwFileVersionLS & 0xffff
        ))
    }
}

#[cfg(not(windows))]
fn file_version(path: &Path) -> Result<String, AppError> {
    pe_version(path).ok_or_else(|| AppError::new(ErrorCode::Invalid, "executable has no version resource").with("path", path.display()))
}

/// The version out of the file itself, for systems without the Windows call: PE headers, then the resource folder (type 16,
/// first id, first language), then VS_FIXEDFILEINFO. Reads only those few pieces, so the size of the game does not matter.
#[cfg(any(test, not(windows)))]
fn pe_version(path: &Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    fn u16_at(b: &[u8], at: usize) -> Option<u64> {
        Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?).into())
    }
    fn u32_at(b: &[u8], at: usize) -> Option<u64> {
        Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?).into())
    }
    let mut file = std::fs::File::open(path).ok()?;
    let mut read = |at: u64, len: u64| {
        file.seek(SeekFrom::Start(at)).ok()?;
        let mut b = Vec::new();
        (&mut file).take(len).read_to_end(&mut b).ok()?;
        Some(b)
    };
    let pe = u32_at(&read(0, 0x40)?, 0x3C)?;
    let head = read(pe, 24 + 240)?;
    if !head.starts_with(b"PE\0\0") {
        return None;
    }
    let directories = if u16_at(&head, 24)? == 0x20B { 24 + 112 } else { 24 + 96 };
    let resources = u32_at(&head, directories + 2 * 8)?;
    let sections = read(pe + 24 + u16_at(&head, 20)?, 40 * u16_at(&head, 6)?)?;
    let in_file = |address: u64| {
        sections.as_chunks::<40>().0.iter().find_map(|s| {
            let (start, size, raw) = (u32_at(s, 12)?, u32_at(s, 16)?, u32_at(s, 20)?);
            (start..start + size).contains(&address).then(|| address - start + raw)
        })
    };
    let base = in_file(resources)?;
    let mut at = 0;
    for wanted in [Some(16), None, None] {
        let count = read(base + at, 16)?;
        let entries = read(base + at + 16, 8 * (u16_at(&count, 12)? + u16_at(&count, 14)?))?;
        let entry = entries.as_chunks::<8>().0.iter().find(|e| wanted.is_none() || u32_at(*e, 0) == wanted)?;
        at = u32_at(entry, 4)? & 0x7FFF_FFFF;
    }
    let address = u32_at(&read(base + at, 4)?, 0)?;
    let info = read(in_file(address)?, 56)?;
    if u32_at(&info, 40)? != 0xFEEF_04BD {
        return None;
    }
    let (high, low) = (u32_at(&info, 48)?, u32_at(&info, 52)?);
    Some(format!("{}.{}.{}.{}", high >> 16, high & 0xffff, low >> 16, low & 0xffff))
}

#[cfg(test)]
mod pe_tests {
    use super::*;

    /// A program with nothing but a version, 1.0.3.0 (made by the SDK's stand-in game).
    const GAME: &[u8] = include_bytes!("../tests/fixtures/version-1.0.3.0.exe");

    #[test]
    fn reads_the_version_on_every_system() {
        let dir = std::env::temp_dir().join(format!("hz-locate-pe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("game.exe");
        std::fs::write(&exe, GAME).unwrap();
        assert_eq!(identify_exe(&exe).unwrap().version, "1.0.3.0");
        assert_eq!(pe_version(&exe).unwrap(), "1.0.3.0");
        // cut anywhere or damaged anywhere: no version or another one, never a crash
        for n in 0..GAME.len() {
            std::fs::write(&exe, &GAME[..n]).unwrap();
            let _ = pe_version(&exe);
            let mut bad = GAME.to_vec();
            bad[n] = 0xFF;
            std::fs::write(&exe, bad).unwrap();
            let _ = pe_version(&exe);
        }
        std::fs::write(&exe, b"MZ").unwrap();
        assert_eq!(identify_exe(&exe).unwrap_err().code, ErrorCode::Invalid);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn agrees_with_windows_about_its_own_programs() {
        let root = std::path::PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()));
        for name in ["explorer.exe", "regedit.exe", "System32/notepad.exe", "System32/cmd.exe", "SysWOW64/cmd.exe"] {
            let exe = root.join(name);
            // Windows tells a program without a manifest that its own files are 6.2, so only the build is compared
            let build = |v: String| v.splitn(3, '.').nth(2).map(str::to_owned);
            assert_eq!(build(pe_version(&exe).unwrap()), build(file_version(&exe).unwrap()), "{name}");
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn reads_version_and_hash_of_a_system_exe() {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let id = identify_exe(&Path::new(&root).join("System32/notepad.exe")).unwrap();
        assert_eq!(id.version.split('.').count(), 4);
        assert_eq!(id.sha256.len(), 64);
    }

    #[test]
    fn exe_without_version_is_an_error() {
        let dir = std::env::temp_dir().join("hz-locate-novers.exe");
        std::fs::write(&dir, b"MZ").unwrap();
        let e = identify_exe(&dir).unwrap_err();
        std::fs::remove_file(&dir).unwrap();
        assert_eq!(e.code, ErrorCode::Invalid);
    }
}

#[cfg(test)]
mod package_tests {
    use super::*;

    #[test]
    fn takes_the_package_version_when_the_exe_has_none() {
        let dir = std::env::temp_dir().join(format!("hz-package-version-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("game.exe");
        std::fs::write(&exe, b"MZ no resources").unwrap();
        assert!(identify_exe(&exe).is_err());
        std::fs::write(dir.join("appxmanifest.xml"), "<?xml version=\"1.0\"?><Package><Identity Name=\"x\" Version=\"1.0.2.1\" /></Package>").unwrap();
        assert_eq!(identify_exe(&exe).unwrap().version, "1.0.2.1");
        std::fs::write(dir.join("MicrosoftGame.Config"), "<Game><Identity Version=\"not a version\"/></Game>").unwrap();
        assert_eq!(identify_exe(&exe).unwrap().version, "1.0.2.1");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
