use hz_kernel::{AppError, ErrorCode};
use std::path::{Path, PathBuf};

/// Mirrors `isSafeRelPath` in contracts/pack.ts: one optional trailing slash marks a directory.
pub fn is_safe_rel_path(raw: &str) -> bool {
    let p = raw.strip_suffix('/').unwrap_or(raw);
    let drive = p.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) && p.as_bytes().get(1) == Some(&b':');
    !(p.is_empty() || p.starts_with('/') || p.contains('\\') || p.contains('\0') || drive)
        && p.split('/').all(|seg| seg != ".." && !seg.is_empty())
}

/// A name Windows treats specially: a device (`NUL`, `COM1`), a trailing dot or space, or a character files cannot hold.
/// Writing such a name does not create a file, so archives holding one are refused on every system.
pub fn is_windows_unsafe_segment(seg: &str) -> bool {
    let stem = seg.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let numbered = stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit();
    seg.ends_with(['.', ' ']) || seg.contains(['<', '>', ':', '"', '|', '?', '*']) || numbered || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
}

/// A pack-supplied relative path that is safe to join onto a root.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SafePath(String);

impl SafePath {
    pub fn parse(raw: &str) -> Result<Self, AppError> {
        if is_safe_rel_path(raw) && !raw.split('/').any(is_windows_unsafe_segment) {
            Ok(Self(raw.to_owned()))
        } else {
            Err(AppError::new(ErrorCode::Unsafe, "unsafe relative path").with("path", raw.escape_debug()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_dir(&self) -> bool {
        self.0.ends_with('/')
    }

    pub fn under(&self, root: &Path) -> PathBuf {
        root.join(self.0.trim_end_matches('/'))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_and_rejects() {
        for ok in ["a", "a/b.dll", "native/", "a b/c"] {
            assert!(SafePath::parse(ok).is_ok(), "{ok}");
        }
        for bad in ["nul", "a/COM1.txt", "a/aux", "x.", "a /b", "a:b", "a/b*", "", "/", "/a", "../a", "a/../b", "a//b", "a\\b", "C:/x", "c:x", "a\0b", "a//", ".."] {
            assert!(SafePath::parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn under_strips_trailing_slash() {
        let p = SafePath::parse("native/").unwrap();
        assert!(p.is_dir());
        assert_eq!(p.under(Path::new("root")), Path::new("root").join("native"));
    }
}
