//! After extraction: every file of the staged pack must be one the index lists, with the same size and sha256, and every
//! listed file must be there. Anything else means the pack is not the reviewed release.
use crate::model::FileHash;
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

fn sha256_file(path: &Path) -> std::io::Result<(String, u64)> {
    let mut f = fs::File::open(path)?;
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
                let (sha, size) = sha256_file(&root.join(rel)).map_err(|e| AppError::new(ErrorCode::Io, e.to_string()))?;
                if size != f.size || sha != f.sha256 {
                    out.push(FileMismatch::Changed(rel.clone()));
                }
            }
        }
    }
    for path in want.keys().filter(|p| !found.iter().any(|f| f == *p)) {
        out.push(FileMismatch::Missing((*path).to_owned()));
    }
    out.sort_by(|a, b| {
        let key = |m: &FileMismatch| match m {
            FileMismatch::Missing(p) | FileMismatch::Extra(p) | FileMismatch::Changed(p) => p.clone(),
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
