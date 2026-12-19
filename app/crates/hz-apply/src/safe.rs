use crate::{ApplyError, Result};
use std::path::{Path, PathBuf};

/// A relative path that is safe to join onto any root: no traversal, drives, backslashes or
/// Windows-hostile names. Stored with `/` separators and without a trailing slash.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SafePath(String);

const RESERVED: &[&str] = &["con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9"];

fn segment_ok(seg: &str) -> bool {
    if seg.is_empty() || seg == "." || seg == ".." || seg.ends_with('.') || seg.ends_with(' ') {
        return false;
    }
    if seg.chars().any(|c| c.is_control() || matches!(c, '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*')) {
        return false;
    }
    let stem = seg.split('.').next().unwrap_or(seg).to_ascii_lowercase();
    !RESERVED.contains(&stem.as_str())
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
        ] {
            assert!(SafePath::parse(bad).is_err(), "{bad:?} should be rejected");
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
