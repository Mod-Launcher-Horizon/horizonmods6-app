use crate::{ApplyError, Result};
use std::path::{Path, PathBuf};

/// A relative path that is safe to join onto any root: no traversal, drives, backslashes or
/// Windows-hostile names. Stored with `/` separators and without a trailing slash.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SafePath(String);

const RESERVED: &[&str] = &["con", "prn", "aux", "nul", "conin$", "conout$"];

/// A device name Windows opens instead of a file: the ones above, and `COM`/`LPT` with a digit (0 too) or a superscript ¹²³.
fn is_device(stem: &str) -> bool {
    let numbered = (stem.starts_with("com") || stem.starts_with("lpt")) && {
        let mut n = stem[3..].chars();
        matches!((n.next(), n.next()), (Some(c), None) if c.is_ascii_digit() || matches!(c, '¹' | '²' | '³'))
    };
    numbered || RESERVED.contains(&stem)
}

fn segment_ok(seg: &str) -> bool {
    if seg.is_empty() || seg == "." || seg == ".." || seg.ends_with('.') || seg.ends_with(' ') {
        return false;
    }
    if seg.chars().any(|c| c.is_control() || matches!(c, '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*')) {
        return false;
    }
    // Windows drops the spaces before the dot too: `nul .txt` is the device.
    let stem = seg.split('.').next().unwrap_or(seg).trim_end().to_ascii_lowercase();
    !is_device(&stem)
}

impl SafePath {
    /// Accepts one optional trailing `/` (a directory marker) and drops it.
    pub fn parse(raw: &str) -> Result<Self> {
        let p = raw.strip_suffix('/').unwrap_or(raw);
        if p.is_empty() || p.starts_with('/') || !p.split('/').all(segment_ok) {
            return Err(ApplyError::Unsafe(raw.to_owned()));
        }
        Ok(Self(p.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn join_to(&self, root: &Path) -> PathBuf {
        self.0.split('/').fold(root.to_path_buf(), |p, s| p.join(s))
    }

    pub fn join(&self, tail: &SafePath) -> SafePath {
        SafePath(format!("{}/{}", self.0, tail.0))
    }

    pub fn file_name(&self) -> &str {
        self.0.rsplit('/').next().unwrap_or(&self.0)
    }

    pub fn parent(&self) -> Option<SafePath> {
        self.0.rsplit_once('/').map(|(p, _)| SafePath(p.to_owned()))
    }

    /// Lowercased form used to detect collisions on case-insensitive filesystems.
    pub fn fold_case(&self) -> String {
        self.0.to_lowercase()
    }
}

impl TryFrom<String> for SafePath {
    type Error = ApplyError;
    fn try_from(s: String) -> Result<Self> {
        Self::parse(&s)
    }
}

impl From<SafePath> for String {
    fn from(p: SafePath) -> String {
        p.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_plain_paths() {
        assert_eq!(SafePath::parse("a/b/c.dll").unwrap().as_str(), "a/b/c.dll");
        assert_eq!(SafePath::parse("dir/").unwrap().as_str(), "dir");
        assert_eq!(SafePath::parse(".hz-backup/x").unwrap().file_name(), "x");
    }

    #[test]
    fn rejects_hostile_paths() {
        for bad in [
            "", "/", "/abs", "../x", "a/../x", "a//b", "a/./b", "C:/x", "C:x", "a\\b", "a/b:stream", "a/CON", "a/nul.txt", "a/b.", "a/b ", "a\0b", "a/b?", "dir//",
            "a/nul .txt", "a/CONIN$", "a/conout$.log", "a/COM0", "a/lpt0.dll", "a/COM¹", "a/lpt².txt", "a/Com³ .x",
        ] {
            assert!(SafePath::parse(bad).is_err(), "{bad:?} should be rejected");
        }
        for ok in ["a/com10", "a/lpt", "a/console.txt", "a/nul_x", "a/coma.txt", "a/com⁴", "a/x nul.txt"] {
            assert!(SafePath::parse(ok).is_ok(), "{ok:?} is an ordinary name");
        }
    }

    #[test]
    fn parent_and_join() {
        let p = SafePath::parse("a/b/c").unwrap();
        assert_eq!(p.parent().unwrap().as_str(), "a/b");
        assert!(SafePath::parse("a").unwrap().parent().is_none());
        assert_eq!(SafePath::parse("a").unwrap().join(&SafePath::parse("b/c").unwrap()).as_str(), "a/b/c");
    }

    #[test]
    fn serde_validates() {
        assert!(serde_json::from_str::<SafePath>("\"../x\"").is_err());
        assert_eq!(serde_json::from_str::<SafePath>("\"a/b\"").unwrap().as_str(), "a/b");
    }
}
