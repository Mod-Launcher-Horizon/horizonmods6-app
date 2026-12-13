//! Deterministic `.hzpack` builder: same folder contents always give identical bytes.
use crate::archive::MANIFEST_NAME;
use crate::manifest::validate;
use crate::safe_path::SafePath;
use hz_kernel::{AppError, ErrorCode};
use std::fs;
use std::io::{Cursor, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

fn io_err(e: impl ToString) -> AppError {
    AppError::new(ErrorCode::Io, e.to_string())
}

fn collect(dir: &Path, prefix: &str, out: &mut Vec<(String, std::path::PathBuf)>) -> Result<(), AppError> {
    for e in fs::read_dir(dir)? {
        let e = e?;
        let name = e.file_name().into_string().map_err(|_| AppError::new(ErrorCode::Invalid, "non-UTF-8 file name"))?;
        let rel = format!("{prefix}{name}");
        let ty = e.file_type()?;
        // History and earlier packs are not content: without this a repository root would pack its own .git and packs/.
        if (ty.is_dir() && name == ".git") || (ty.is_file() && name.to_ascii_lowercase().ends_with(".hzpack")) {
            continue;
        }
        if ty.is_symlink() {
            return Err(AppError::new(ErrorCode::Unsafe, "symlinks are not allowed in a pack").with("path", rel));
        }
        if ty.is_dir() {
            collect(&e.path(), &format!("{rel}/"), out)?;
        } else {
            SafePath::parse(&rel)?;
            out.push((rel, e.path()));
        }
    }
    Ok(())
}

pub fn build_pack(folder: &Path) -> Result<Vec<u8>, AppError> {
    let manifest = fs::read_to_string(folder.join(MANIFEST_NAME))?;
    let value = serde_json::from_str(&manifest).map_err(|e| AppError::new(ErrorCode::Invalid, e.to_string()))?;
    validate(&value).map_err(|issues| {
        let codes: Vec<&str> = issues.iter().map(|i| i.code).collect();
        AppError::new(ErrorCode::Invalid, "pack.json failed validation").with("issues", codes.join(","))
    })?;

    let mut files = Vec::new();
    collect(folder, "", &mut files)?;
    files.sort();

    let opts = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(6))
        .last_modified_time(DateTime::default())
        .unix_permissions(0o644);
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, path) in files {
        zip.start_file(name, opts).map_err(io_err)?;
        zip.write_all(&fs::read(path)?)?;
    }
    Ok(zip.finish().map_err(io_err)?.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::{Limits, extract, read_manifest};
    use hz_kernel::CancelToken;

    const MANIFEST: &str = r#"{"ident":"aa/bb","title":"T","rev":"1.0.0","blurb":"By HorizonMods","credits":[{"who":"X","role":"r"}],
        "licence":"MIT","class":"asset","target":{"game":"gta6","builds":["1.0"]},"place":[{"src":"d/","dest":"game:/horizon/d/"}]}"#;

    fn folder() -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join("pack.json"), MANIFEST).unwrap();
        fs::create_dir(t.path().join("d")).unwrap();
        fs::write(t.path().join("d/b.txt"), "bbb").unwrap();
        fs::write(t.path().join("d/a.txt"), "aaa").unwrap();
        t
    }

    #[test]
    fn build_is_reproducible_and_roundtrips() {
        let t = folder();
        let one = build_pack(t.path()).unwrap();
        // touch file mtimes: output must not depend on them
        fs::write(t.path().join("d/a.txt"), "aaa").unwrap();
        assert_eq!(one, build_pack(t.path()).unwrap());
        assert_eq!(read_manifest(Cursor::new(&one)).unwrap().ident, "aa/bb");

        let out = tempfile::tempdir().unwrap();
        let r = extract(Cursor::new(&one), out.path(), &Limits::default(), &CancelToken::new()).unwrap();
        assert_eq!(r.files, 3);
        assert_eq!(fs::read_to_string(out.path().join("d/b.txt")).unwrap(), "bbb");
    }

    #[test]
    fn invalid_manifest_is_refused() {
        let t = folder();
        fs::write(t.path().join("pack.json"), "{}").unwrap();
        assert_eq!(build_pack(t.path()).unwrap_err().code, ErrorCode::Invalid);
    }

    fn raw_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = ZipWriter::new(Cursor::new(Vec::new()));
        for (n, d) in entries {
            z.start_file(*n, SimpleFileOptions::default()).unwrap();
            z.write_all(d).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    fn try_extract(zip: &[u8], limits: &Limits) -> Result<(), AppError> {
        let out = tempfile::tempdir().unwrap();
        extract(Cursor::new(zip), out.path(), limits, &CancelToken::new()).map(|_| ())
    }

    #[test]
    fn rejects_zip_slip_and_limits() {
        let m = MANIFEST.as_bytes();
        let slip = raw_zip(&[("pack.json", m), ("../evil.txt", b"x")]);
        assert_eq!(try_extract(&slip, &Limits::default()).unwrap_err().code, ErrorCode::Unsafe);
        let win = raw_zip(&[("pack.json", m), ("C:/evil.txt", b"x")]);
        assert_eq!(try_extract(&win, &Limits::default()).unwrap_err().code, ErrorCode::Unsafe);

        let ok = raw_zip(&[("pack.json", m), ("a.txt", b"x"), ("b.txt", b"y")]);
        let few = Limits { max_files: 2, ..Limits::default() };
        assert_eq!(try_extract(&ok, &few).unwrap_err().code, ErrorCode::LimitExceeded);
        let small = Limits { max_total_bytes: 10, ..Limits::default() };
        assert_eq!(try_extract(&ok, &small).unwrap_err().code, ErrorCode::LimitExceeded);

        let bomb = raw_zip(&[("pack.json", m), ("zeros.bin", &vec![0u8; 4 << 20])]);
        assert_eq!(try_extract(&bomb, &Limits::default()).unwrap_err().code, ErrorCode::LimitExceeded);
    }

    #[test]
    fn missing_manifest_and_cancel() {
        let none = raw_zip(&[("a.txt", b"x")]);
        assert_eq!(try_extract(&none, &Limits::default()).unwrap_err().code, ErrorCode::Invalid);
        let ok = raw_zip(&[("pack.json", MANIFEST.as_bytes())]);
        let c = CancelToken::new();
        c.cancel();
        let out = tempfile::tempdir().unwrap();
        let e = extract(Cursor::new(&ok), out.path(), &Limits::default(), &c).unwrap_err();
        assert_eq!(e.code, ErrorCode::Cancelled);
    }
}
