//! After extraction: every file of the staged pack must be one the index lists, with the same size and sha256, and every
//! listed file must be there. Anything else means the pack is not the reviewed release.
use crate::model::{FileHash, Release};
use hz_kernel::{AppError, ErrorCode};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileMismatch {
    Missing(String),
    Extra(String),
    Changed(String),
    /// Something in a release that the index lists by one hash only: it does not say what.
    Unknown,
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) -> std::io::Result<()> {
    for e in fs::read_dir(dir)? {
        let e = e?;
        let ty = e.file_type()?;
        let p = e.path();
        if ty.is_dir() {
            walk(root, &p, out)?;
        } else {
            // Links and other special files are listed so they show up as Extra; staging never creates them.
            let rel = p.strip_prefix(root).map_err(std::io::Error::other)?;
            out.push(rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"));
        }
    }
    Ok(())
}

/// Waits a moment for a file that another program, such as a virus scanner, has open.
fn sha256_file(path: &Path) -> std::io::Result<(String, u64)> {
    let mut f = hz_kernel::when_free(|| fs::File::open(path))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut size = 0u64;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        h.update(&buf[..n]);
    }
    Ok((hex::encode(h.finalize()), size))
}

fn unreadable(path: &str, e: &std::io::Error) -> AppError {
    AppError::new(ErrorCode::Io, format!("{path}: {}", hz_kernel::io_message(e)))
}

/// The hash of a whole file list, as the index gives it for a release with many files.
pub fn list_sha256(files: &[FileHash]) -> String {
    let list = serde_json::to_value(files).unwrap_or_default();
    hex::encode(Sha256::digest(hz_atlas::canon::canonical_json(&list).as_bytes()))
}

/// Compares the files under `root` with what the index says about the release: Ok(()) only when they match exactly.
/// A release listed by one hash can't say which of its other files differs: then the difference is `Unknown`.
pub fn check_release(root: &Path, release: &Release) -> Result<Result<(), Vec<FileMismatch>>, AppError> {
    let Some(all) = &release.all_files else { return check_files(root, &release.files) };
    let io = |e: std::io::Error| AppError::new(ErrorCode::Io, e.to_string());
    let mut found = Vec::new();
    walk(root, root, &mut found).map_err(io)?;
    if let Some(gone) = release.files.iter().find(|f| !found.contains(&f.path)) {
        return Ok(Err(vec![FileMismatch::Missing(gone.path.clone())]));
    }
    if found.len() as u64 != all.count {
        return Ok(Err(vec![FileMismatch::Unknown]));
    }
    found.sort();
    let mut list = Vec::with_capacity(found.len());
    for path in found {
        let (sha256, size) = sha256_file(&root.join(&path)).map_err(|e| unreadable(&path, &e))?;
        if release.files.iter().any(|f| f.path == path && (f.sha256 != sha256 || f.size != size)) {
            return Ok(Err(vec![FileMismatch::Changed(path)]));
        }
        list.push(FileHash { path, sha256, size });
    }
    Ok(if list_sha256(&list) == all.sha256 { Ok(()) } else { Err(vec![FileMismatch::Unknown]) })
}

/// Compares the files under `root` (the extracted pack) with the index's list. Ok(()) only when they match exactly;
/// otherwise every difference, sorted by path.
pub fn check_files(root: &Path, expected: &[FileHash]) -> Result<Result<(), Vec<FileMismatch>>, AppError> {
    let mut found = Vec::new();
    walk(root, root, &mut found).map_err(|e| AppError::new(ErrorCode::Io, e.to_string()))?;
    let want: BTreeMap<&str, &FileHash> = expected.iter().map(|f| (f.path.as_str(), f)).collect();
    let mut out = Vec::new();
    for rel in &found {
        match want.get(rel.as_str()) {
            None => out.push(FileMismatch::Extra(rel.clone())),
            Some(f) => {
                let (sha, size) = sha256_file(&root.join(rel)).map_err(|e| unreadable(rel, &e))?;
                if size != f.size || sha != f.sha256 {
                    out.push(FileMismatch::Changed(rel.clone()));
                }
            }
        }
    }
    let found: std::collections::HashSet<&str> = found.iter().map(String::as_str).collect();
    for path in want.keys().filter(|p| !found.contains(*p)) {
        out.push(FileMismatch::Missing((*path).to_owned()));
    }
    out.sort_by(|a, b| {
        let key = |m: &FileMismatch| match m {
            FileMismatch::Missing(p) | FileMismatch::Extra(p) | FileMismatch::Changed(p) => p.clone(),
            FileMismatch::Unknown => String::new(),
        };
        key(a).cmp(&key(b))
    });
    Ok(if out.is_empty() { Ok(()) } else { Err(out) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fh(path: &str, body: &[u8]) -> FileHash {
        FileHash { path: path.into(), sha256: hex::encode(Sha256::digest(body)), size: body.len() as u64 }
    }

    #[test]
    fn a_release_listed_by_one_hash_matches_only_the_same_files() {
        let dir = tempfile::tempdir().unwrap();
        let write = |p: &str, b: &[u8]| {
            fs::create_dir_all(dir.path().join(p).parent().unwrap()).unwrap();
            fs::write(dir.path().join(p), b).unwrap();
        };
        let all = vec![fh("a/é.dds", b"1"), fh("a/b.dds", b"2"), fh("native/dusk.dll", b"MZ"), fh("pack.json", b"{}")];
        for (f, b) in all.iter().zip([&b"1"[..], b"2", b"MZ", b"{}"]) {
            write(&f.path, b);
        }
        let mut sorted = all.clone();
        sorted.sort_by(|a, b| a.path.cmp(&b.path));
        let release: Release = serde_json::from_value(serde_json::json!({
            "rev": "1.0.0", "archive": { "sha256": "a".repeat(64), "size": 1, "at": "x" },
            "files": [fh("native/dusk.dll", b"MZ")], "allFiles": { "count": 4, "sha256": list_sha256(&sorted) },
        })).unwrap();
        let check = || check_release(dir.path(), &release).unwrap();
        assert_eq!(check(), Ok(()));

        write("a/b.dds", b"3");
        assert_eq!(check(), Err(vec![FileMismatch::Unknown]), "a changed picture");
        write("a/b.dds", b"2");
        write("extra.txt", b"");
        assert_eq!(check(), Err(vec![FileMismatch::Unknown]), "one file too many");
        fs::rename(dir.path().join("extra.txt"), dir.path().join("a/c.dds")).unwrap();
        fs::remove_file(dir.path().join("a/b.dds")).unwrap();
        assert_eq!(check(), Err(vec![FileMismatch::Unknown]), "the same number, another name");
        fs::remove_file(dir.path().join("a/c.dds")).unwrap();
        write("a/b.dds", b"2");
        write("native/dusk.dll", b"MZ!");
        assert_eq!(check(), Err(vec![FileMismatch::Changed("native/dusk.dll".into())]), "code is named");
        fs::remove_file(dir.path().join("native/dusk.dll")).unwrap();
        assert_eq!(check(), Err(vec![FileMismatch::Missing("native/dusk.dll".into())]));
    }

    /// The index repository makes the same hash: its test holds the same list and value.
    #[test]
    fn the_hash_of_a_list_is_the_one_the_index_repository_makes() {
        let list = [fh("a/b.dds", b"2"), fh("a/é.dds", b"1"), fh("pack.json", b"{}")];
        assert_eq!(list_sha256(&list), "a2f1ae780ecfe35885c48c446d8b494545e03723fe2a77e2c6f4c74692734c7f");
    }

    #[test]
    fn matches_and_reports_every_difference() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("native")).unwrap();
        fs::write(dir.path().join("pack.json"), b"{}").unwrap();
        fs::write(dir.path().join("native/dusk.dll"), b"MZ").unwrap();
        let list = vec![fh("native/dusk.dll", b"MZ"), fh("pack.json", b"{}")];
        assert_eq!(check_files(dir.path(), &list).unwrap(), Ok(()));

        fs::write(dir.path().join("native/dusk.dll"), b"MZ!").unwrap();
        fs::write(dir.path().join("native/extra.asi"), b"x").unwrap();
        fs::remove_file(dir.path().join("pack.json")).unwrap();
        assert_eq!(
            check_files(dir.path(), &list).unwrap(),
            Err(vec![FileMismatch::Changed("native/dusk.dll".into()), FileMismatch::Extra("native/extra.asi".into()), FileMismatch::Missing("pack.json".into())])
        );
    }
}
