use hz_kernel::{AppError, ErrorCode};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExeIdentity {
    /// Dotted file version, e.g. "1.0.2.1".
    pub version: String,
    pub sha256: String,
}

/// Reads the exe's file version and hash; feed both to `hz_atlas::identify`.
pub fn identify_exe(path: &Path) -> Result<ExeIdentity, AppError> {
    Ok(ExeIdentity { version: file_version(path)?, sha256: hz_pack::hash::sha256_file(path)? })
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
fn file_version(_path: &Path) -> Result<String, AppError> {
    Err(AppError::new(ErrorCode::Unsupported, "reading exe versions is only supported on Windows"))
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
