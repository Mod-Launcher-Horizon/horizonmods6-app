use std::path::Path;

/// The name old programs, and often %TEMP%, write for a folder: `C:\Users\ANNLEE~1` for `C:\Users\Ann Lee`. The long name again
/// where the drive keeps no short ones, None when the folder is not there.
#[cfg(windows)]
pub fn short_name(path: &Path) -> Option<String> {
    use windows::Win32::Storage::FileSystem::GetShortPathNameW;
    let mut out = [0u16; 1024];
    // SAFETY: the string ends with a zero and, like the buffer, lives until the call returns.
    let n = unsafe { GetShortPathNameW(&windows::core::HSTRING::from(path), Some(&mut out)) } as usize;
    out.get(..n).filter(|s| !s.is_empty()).map(String::from_utf16_lossy)
}

#[cfg(not(windows))]
pub fn short_name(_: &Path) -> Option<String> {
    None
}
