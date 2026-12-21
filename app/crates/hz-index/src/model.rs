//! The signed index payload (pack-manifest-v2 §3). Unknown fields are ignored so a newer index still reads; everything the
//! launcher acts on is required.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Index {
    pub kind: String,
    pub schema: u32,
    /// Strictly increasing; a launcher never accepts a lower one than it has seen (rollback).
    pub seq: u64,
    pub issued_at: String,
    pub expires_at: String,
    #[serde(default)]
    pub mods: Vec<IndexMod>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexMod {
    pub ident: String,
    /// Mod-level: disables every release.
    #[serde(default)]
    pub revoked: Option<Revocation>,
    /// For people aged 18 and over. Optional: an index without the mark says nothing about it.
    #[serde(default, alias = "nsfw")]
    pub adult: bool,
    #[serde(default)]
    pub releases: Vec<Release>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Revocation {
    pub at: String,
    pub reason: String,
    #[serde(default, rename = "ref")]
    pub reference: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Archive {
    pub sha256: String,
    pub size: u64,
    /// Where the reviewed archive lives, e.g. github:owner/repo@<commit>:path.
    pub at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileHash {
    pub path: String,
    pub sha256: String,
    pub size: u64,
}

/// A release's whole file list as one hash: sha256 of the canonical JSON of all its files (path, sha256, size; sorted by path).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileList {
    pub count: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub rev: String,
    #[serde(default = "release")]
    pub channel: String,
    #[serde(default)]
    pub builds: Vec<String>,
    pub archive: Archive,
    /// Every file in the archive, sorted by path; the launcher checks them after extraction. With `all_files`, only its code.
    pub files: Vec<FileHash>,
    /// For a release with many files: all of them as one hash, so the index every launcher downloads stays small.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all_files: Option<FileList>,
    #[serde(default)]
    pub revoked: Option<Revocation>,
    /// Withdrawn by its creator or by staff (yanked, or the mod deleted): no longer offered for install or update, but copies
    /// already installed keep working. Only `revoked` disables them.
    #[serde(default)]
    pub withdrawn: bool,
}

fn release() -> String {
    "release".into()
}

impl Index {
    pub fn find_mod(&self, ident: &str) -> Option<&IndexMod> {
        self.mods.iter().find(|m| m.ident == ident)
    }

    /// The release, if it is in the index; revoked ones included (check `is_revoked`).
    pub fn find(&self, ident: &str, rev: &str) -> Option<&Release> {
        self.find_mod(ident)?.releases.iter().find(|r| r.rev == rev)
    }

    /// Revoked, by itself or through its mod. A release that is not in the index is not "revoked": it is unknown.
    pub fn is_revoked(&self, ident: &str, rev: &str) -> bool {
        self.find_mod(ident).is_some_and(|m| m.revoked.is_some() || m.releases.iter().any(|r| r.rev == rev && r.revoked.is_some()))
    }

    /// The highest installable release on `channel`: not revoked, not withdrawn (semver order; revisions that do not parse are skipped).
    pub fn latest(&self, ident: &str, channel: &str) -> Option<&Release> {
        let m = self.find_mod(ident).filter(|m| m.revoked.is_none())?;
        m.releases
            .iter()
            .filter(|r| r.channel == channel && r.revoked.is_none() && !r.withdrawn)
            .filter_map(|r| semver::Version::parse(&r.rev).ok().map(|v| (v, r)))
            .max_by(|a, b| a.0.cmp(&b.0))
            .map(|(_, r)| r)
    }

    /// The release whose archive has this hash: how a sideloaded file is recognised as a reviewed release.
    pub fn by_archive(&self, sha256: &str) -> Option<(&IndexMod, &Release)> {
        self.mods.iter().find_map(|m| m.releases.iter().find(|r| r.archive.sha256.eq_ignore_ascii_case(sha256)).map(|r| (m, r)))
    }

    /// Every installed release that must now be disabled: (ident, rev) pairs from `installed` that are revoked.
    pub fn revoked_among<'a>(&self, installed: impl IntoIterator<Item = (&'a str, &'a str)>) -> Vec<(&'a str, &'a str)> {
        installed.into_iter().filter(|(i, r)| self.is_revoked(i, r)).collect()
    }
}
