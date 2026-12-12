use hz_kernel::{AppError, ErrorCode};
use std::path::{Path, PathBuf};

/// Mirrors `isSafeRelPath` in contracts/pack.ts: one optional trailing slash marks a directory.
pub fn is_safe_rel_path(raw: &str) -> bool {
    let p = raw.strip_suffix('/').unwrap_or(raw);
    let drive = p.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) && p.as_bytes().get(1) == Some(&b':');
    !(p.is_empty() || p.starts_with('/') || p.contains('\\') || p.contains('\0') || drive)
        && p.split('/').all(|seg| seg != ".." && !seg.is_empty())
}

/// A pack-supplied relative path that is safe to join onto a root.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SafePath(String);

impl SafePath {
    pub fn parse(raw: &str) -> Result<Self, AppError> {
        if is_safe_rel_path(raw) {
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
        for bad in ["", "/", "/a", "../a", "a/../b", "a//b", "a\\b", "C:/x", "c:x", "a\0b", "a//", ".."] {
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
