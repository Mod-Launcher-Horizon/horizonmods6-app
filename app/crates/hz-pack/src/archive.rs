//! Reading and safely extracting `.hzpack` archives (untrusted input).
use crate::manifest::{PackManifest, validate};
use crate::safe_path::SafePath;
use hz_kernel::{AppError, CancelToken, ErrorCode};
use std::collections::BTreeSet;
use std::fs;
use std::io::{Read, Seek};
use std::path::Path;
use zip::ZipArchive;

pub const MANIFEST_NAME: &str = "pack.json";
const MANIFEST_MAX: u64 = 1024 * 1024;
/// Tiny entries can legitimately compress extremely well, so the ratio only applies above this size.
const RATIO_MIN_SIZE: u64 = 64 * 1024;

#[derive(Debug, Clone)]
pub struct Limits {
    pub max_files: usize,
    pub max_total_bytes: u64,
    pub max_ratio: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self { max_files: 20_000, max_total_bytes: 8 << 30, max_ratio: 200 }
    }
}

#[derive(Debug)]
pub struct Extracted {
    pub manifest: PackManifest,
    pub files: usize,
    pub bytes: u64,
}

fn limit(msg: &str) -> AppError {
    AppError::new(ErrorCode::LimitExceeded, msg)
}

fn bad(e: impl ToString) -> AppError {
    AppError::new(ErrorCode::Invalid, e.to_string())
}

/// The zip reader's own words ("Could not find EOCD") say nothing to a player with a half-downloaded or wrong file.
fn not_a_pack(_: zip::result::ZipError) -> AppError {
    AppError::new(ErrorCode::Invalid, "This file is damaged or is not a mod pack. Download it again, and check that you have the .hzpack file.")
}

/// `pack.json` as it is written, not checked.
pub fn read_manifest_json<R: Read + Seek>(reader: R) -> Result<serde_json::Value, AppError> {
    json_of(&mut ZipArchive::new(reader).map_err(not_a_pack)?)
}

pub fn read_manifest<R: Read + Seek>(reader: R) -> Result<PackManifest, AppError> {
    manifest_of(&mut ZipArchive::new(reader).map_err(not_a_pack)?)
}

fn json_of<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Result<serde_json::Value, AppError> {
    let entry = zip.by_name(MANIFEST_NAME).map_err(|_| AppError::new(ErrorCode::Invalid, "This archive has no pack.json, so it is not a mod pack for HorizonMods."))?;
    if entry.size() > MANIFEST_MAX {
        return Err(limit("pack.json too large"));
    }
    let mut text = String::new();
    entry.take(MANIFEST_MAX).read_to_string(&mut text).map_err(bad)?;
    serde_json::from_str(&text).map_err(bad)
}

fn manifest_of<R: Read + Seek>(zip: &mut ZipArchive<R>) -> Result<PackManifest, AppError> {
    validate(&json_of(zip)?).map_err(|issues| {
        // the first problem in words, with the field it is in
        let first = issues.first().map(|i| if i.path.is_empty() { i.message.clone() } else { format!("{}: {}", i.path, i.message) }).unwrap_or_default();
        let more = if issues.len() > 1 { format!("; {} more", issues.len() - 1) } else { String::new() };
        AppError::new(ErrorCode::Invalid, "pack.json failed validation").with("issues", format!("{first}{more}"))
    })
}

/// Extracts into `dest` (which must not already contain the pack's files).
pub fn extract<R: Read + Seek>(
    reader: R,
    dest: &Path,
    limits: &Limits,
    cancel: &CancelToken,
) -> Result<Extracted, AppError> {
    let mut zip = ZipArchive::new(reader).map_err(not_a_pack)?;
    let manifest = manifest_of(&mut zip)?;
    if zip.len() > limits.max_files {
        return Err(limit("too many files"));
    }

    // Pre-scan on declared sizes so nothing is written for an obviously hostile archive.
    let mut seen = BTreeSet::new();
    let mut declared: u64 = 0;
    for i in 0..zip.len() {
        let e = zip.by_index_raw(i).map_err(bad)?;
        let name = e.name().map_err(bad)?.into_owned();
        SafePath::parse(&name)?;
        if !seen.insert(name.clone()) {
            return Err(AppError::new(ErrorCode::Invalid, "duplicate entry").with("name", name));
        }
        if e.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000) {
            return Err(AppError::new(ErrorCode::Unsafe, "symlink entries are not allowed").with("name", name));
        }
        declared = declared.saturating_add(e.size());
        if e.size() >= RATIO_MIN_SIZE && e.size() / e.compressed_size().max(1) > limits.max_ratio {
            return Err(limit("compression ratio too high").with("name", name));
        }
    }
    if declared > limits.max_total_bytes {
        return Err(limit("archive too large when uncompressed"));
    }

    let (mut files, mut bytes) = (0usize, 0u64);
    for i in 0..zip.len() {
        if cancel.is_cancelled() {
            return Err(AppError::new(ErrorCode::Cancelled, "extraction cancelled"));
        }
        let entry = zip.by_index(i).map_err(bad)?;
        let rel = SafePath::parse(&entry.name().map_err(bad)?)?;
        let target = rel.under(dest);
        if rel.is_dir() || entry.is_dir() {
            fs::create_dir_all(&target)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        // Headers can lie: cap what is actually read at the declared size and the remaining budget.
        let budget = entry.size().min(limits.max_total_bytes - bytes);
        let mut out = fs::OpenOptions::new().write(true).create_new(true).open(&target)?;
        let written = std::io::copy(&mut entry.take(budget + 1), &mut out)?;
        if written > budget {
            return Err(limit("entry larger than declared"));
        }
        bytes += written;
        files += 1;
    }
    Ok(Extracted { manifest, files, bytes })
}
