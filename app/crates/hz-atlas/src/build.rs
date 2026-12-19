//! Matching an installed exe against the Atlas and against a pack's target builds.
use crate::model::{Atlas, AtlasBuild};
use std::cmp::Ordering;

fn parts(v: &str) -> Option<Vec<u64>> {
    v.split('.').map(|p| p.parse().ok()).collect()
}

/// Numeric dotted-version comparison; missing trailing parts count as zero ("1.0.3" == "1.0.3.0").
fn cmp_versions(a: &[u64], b: &[u64]) -> Ordering {
    (0..a.len().max(b.len())).map(|i| a.get(i).unwrap_or(&0).cmp(b.get(i).unwrap_or(&0))).find(|o| o.is_ne()).unwrap_or(Ordering::Equal)
}

/// Finds the Atlas entry for an exe. A hash, when the Atlas records one, must match: the same
/// version with a different hash means a modified or unknown exe.
pub fn identify<'a>(atlas: &'a Atlas, exe_version: &str, exe_sha256: &str) -> Option<&'a AtlasBuild> {
    let version = parts(exe_version)?;
    atlas.builds.iter().find(|b| {
        parts(&b.exe_version).is_some_and(|v| cmp_versions(&v, &version).is_eq())
            && b.exe_sha256.as_deref().is_none_or(|h| h.eq_ignore_ascii_case(exe_sha256))
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compat {
    Compatible,
    /// The game is newer than anything the pack targets; the pack may need an update.
    NeedsUpdate,
    /// The game is older than the pack's targets.
    Incompatible,
    Unknown,
}

pub fn compare_builds(installed: Option<&str>, pack_targets: &[String]) -> Compat {
    let Some(installed) = installed.and_then(parts) else { return Compat::Unknown };
    let targets: Vec<Vec<u64>> = pack_targets.iter().filter_map(|t| parts(t)).collect();
    if targets.is_empty() {
        return Compat::Unknown;
    }
    if targets.iter().any(|t| cmp_versions(t, &installed).is_eq()) {
        Compat::Compatible
    } else if targets.iter().all(|t| cmp_versions(t, &installed).is_lt()) {
        Compat::NeedsUpdate
    } else {
        Compat::Incompatible
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Deploy;

    fn atlas() -> Atlas {
        let b = |id: &str, v: &str, sha: Option<&str>| AtlasBuild {
            id: id.into(),
            exe_version: v.into(),
            exe_sha256: sha.map(str::to_owned),
            hooks: vec![],
            deploy: Deploy::Hardlink,
            notes: String::new(),
        };
        Atlas { schema: 1, game: "horizon".into(), issued_at: String::new(), builds: vec![b("one", "1.0.2.1", Some("abc")), b("two", "1.0.3", None)] }
    }

    #[test]
    fn identify_by_version_and_hash() {
        let a = atlas();
        assert_eq!(identify(&a, "1.0.2.1", "ABC").unwrap().id, "one");
        assert!(identify(&a, "1.0.2.1", "other").is_none());
        assert_eq!(identify(&a, "1.0.3.0", "whatever").unwrap().id, "two");
        assert!(identify(&a, "9.9", "abc").is_none());
        assert!(identify(&a, "garbage", "abc").is_none());
    }

    #[test]
    fn compare() {
        let t = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(compare_builds(Some("1.0.3"), &t(&["1.0.2.1", "1.0.3.0"])), Compat::Compatible);
        assert_eq!(compare_builds(Some("1.0.4"), &t(&["1.0.3"])), Compat::NeedsUpdate);
        assert_eq!(compare_builds(Some("1.0.1"), &t(&["1.0.3"])), Compat::Incompatible);
        assert_eq!(compare_builds(Some("1.0.3"), &t(&["1.0.1", "1.0.9"])), Compat::Incompatible);
        assert_eq!(compare_builds(None, &t(&["1.0"])), Compat::Unknown);
        assert_eq!(compare_builds(Some("1.0"), &[]), Compat::Unknown);
        assert_eq!(compare_builds(Some("1.10"), &t(&["1.9"])), Compat::NeedsUpdate);
    }
}
