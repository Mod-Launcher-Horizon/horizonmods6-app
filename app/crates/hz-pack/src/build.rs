//! Deterministic `.hzpack` builder: same folder contents always give identical bytes.
use crate::archive::{Limits, MANIFEST_NAME, RATIO_MIN_SIZE};
use crate::manifest::validate;
use crate::safe_path::SafePath;
use hz_kernel::{AppError, ErrorCode};
use std::cell::Cell;
use std::collections::HashSet;
use std::fs;
use std::io::{Cursor, Write};
use std::path::Path;
use std::rc::Rc;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

fn io_err(e: impl ToString) -> AppError {
    AppError::new(ErrorCode::Io, e.to_string())
}

fn collect(dir: &Path, prefix: &str, exclude: &[String], out: &mut Vec<(String, std::path::PathBuf)>) -> Result<(), AppError> {
    for e in fs::read_dir(dir)? {
        let e = e?;
        let name = e.file_name().into_string().map_err(|_| AppError::new(ErrorCode::Invalid, "non-UTF-8 file name"))?;
        let rel = format!("{prefix}{name}");
        let ty = e.file_type()?;
        // History and earlier packs are not content: without this a repository root would pack its own .git and packs/.
        // In a submodule or a second working tree `.git` is a file, which names a folder on the creator's computer.
        if name == ".git" || (ty.is_dir() && name == "node_modules") || (ty.is_file() && name.to_ascii_lowercase().ends_with(".hzpack")) {
            continue;
        }
        if ty.is_symlink() {
            if is_excluded(&rel, exclude) {
                continue;
            }
            return Err(AppError::new(ErrorCode::Unsafe, "symlinks are not allowed in a pack").with("path", rel));
        }
        if ty.is_dir() {
            collect(&e.path(), &format!("{rel}/"), exclude, out)?;
        } else {
            SafePath::parse(&rel)?;
            out.push((rel, e.path()));
        }
    }
    Ok(())
}

pub fn build_pack(folder: &Path) -> Result<Vec<u8>, AppError> {
    build_pack_excluding(folder, &[])
}

/// Whether a file is what Git LFS leaves in place of the real one.
fn is_lfs_stub(path: &Path) -> bool {
    const HEAD: &[u8] = b"version https://git-lfs.github.com/spec/v1";
    fs::metadata(path).is_ok_and(|m| m.len() < 1024) && fs::read(path).is_ok_and(|b| b.starts_with(HEAD))
}

/// Whether `path` is one of the left-out entries: the file itself, or anything under a left-out folder.
pub fn is_excluded(path: &str, exclude: &[String]) -> bool {
    exclude.iter().any(|e| {
        let e = e.trim_end_matches('/');
        path == e || path.strip_prefix(e).is_some_and(|rest| rest.starts_with('/'))
    })
}

/// Why a kept file looks like a private key or secret that must not be published, or `None`.
/// Name checks are cheap and run first; then a peek at the head catches a renamed PEM private key
/// (a public key or certificate is not flagged). A creator who means to ship such a file leaves it out of the build on purpose.
fn secret_reason(rel: &str, path: &Path) -> Option<&'static str> {
    let base = rel.rsplit('/').next().unwrap_or(rel).to_ascii_lowercase();
    // SSH private keys are extension-less; the matching `.pub` is public and fine.
    if matches!(base.as_str(), "id_rsa" | "id_ed25519" | "id_ecdsa" | "id_dsa") {
        return Some("an SSH private key");
    }
    // `.env` holds secrets; the committed example/template files do not.
    if base == ".env" || (base.starts_with(".env.") && !matches!(base.as_str(), ".env.example" | ".env.sample" | ".env.template" | ".env.dist")) {
        return Some("an environment file that usually holds secrets");
    }
    // Binary key stores are almost never mod content.
    if let Some((_, ext)) = base.rsplit_once('.')
        && matches!(ext, "pfx" | "p12" | "jks" | "keystore")
    {
        return Some("a key store");
    }
    // A PEM private key under any name: read only the head so a large binary is not read in full.
    use std::io::Read;
    let mut head = [0u8; 1024];
    let n = fs::File::open(path).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
    if head[..n].windows(16).any(|w| w == b"PRIVATE KEY-----") {
        return Some("a private key");
    }
    None
}

/// Like `build_pack`, but the files and folders named in `exclude` (paths inside the folder) stay out of the pack. `pack.json` cannot be left out,
/// and a left-out file must not be one the manifest still relies on: every `place` rule that has files in the folder keeps at least one, and every `entry` and the launch program are in the pack.
pub fn build_pack_excluding(folder: &Path, exclude: &[String]) -> Result<Vec<u8>, AppError> {
    Ok(build_pack_up_to(folder, exclude, u64::MAX)?.unwrap_or_default())
}

/// Like `build_pack_excluding`, but stops as soon as the pack is larger than `max` bytes: then `None`. A folder of some gigabytes is
/// not read and packed in memory to the end only to be refused.
pub fn build_pack_up_to(folder: &Path, exclude: &[String], max: u64) -> Result<Option<Vec<u8>>, AppError> {
    for e in exclude {
        SafePath::parse(e.trim_end_matches('/'))?;
        if e == MANIFEST_NAME {
            return Err(AppError::new(ErrorCode::Invalid, "pack.json is the manifest and cannot be left out"));
        }
    }
    let manifest = fs::read_to_string(folder.join(MANIFEST_NAME))?;
    let value = serde_json::from_str(&manifest).map_err(|e| AppError::new(ErrorCode::Invalid, e.to_string()))?;
    let parsed = validate(&value).map_err(|issues| {
        let codes: Vec<&str> = issues.iter().map(|i| i.code).collect();
        AppError::new(ErrorCode::Invalid, "pack.json failed validation").with("issues", codes.join(","))
    })?;
    // `Value` keeps the last of two fields with one name; the launcher refuses such a file, so nobody could install the pack.
    serde_json::from_str::<crate::PackManifest>(&manifest).map_err(|e| AppError::new(ErrorCode::Invalid, format!("pack.json: {e}")))?;

    let mut all = Vec::new();
    collect(folder, "", exclude, &mut all)?;
    let (left_out, mut files): (Vec<_>, Vec<_>) = all.into_iter().partition(|(name, _)| is_excluded(name, exclude));
    files.sort();
    let under = |set: &[(String, std::path::PathBuf)], src: &str| set.iter().any(|(n, _)| n == src || n.strip_prefix(src.trim_end_matches('/')).is_some_and(|r| r.starts_with('/')));
    for p in &parsed.place {
        if !under(&left_out, &p.src) && !under(&files, &p.src) {
            return Err(AppError::new(ErrorCode::Invalid, format!("pack.json installs {}, but there is no such file or folder here", p.src)).with("path", p.src.clone()));
        }
        if under(&left_out, &p.src) && !under(&files, &p.src) {
            return Err(AppError::new(ErrorCode::Invalid, format!("every file {} installs was left out", p.src)).with("path", p.src.clone()));
        }
    }
    for e in &parsed.entry {
        if left_out.iter().any(|(n, _)| *n == e.file) {
            return Err(AppError::new(ErrorCode::Invalid, format!("{} is the code this mod runs and cannot be left out", e.file)).with("path", e.file.clone()));
        }
    }
    // A repository usually holds the source, not the built file: without this the pack would install and do nothing.
    if let Some(code) = parsed.entry.iter().map(|e| &e.file).chain(parsed.launch.iter().map(|l| &l.exe)).find(|f| !files.iter().any(|(n, _)| n == *f)) {
        return Err(AppError::new(ErrorCode::Invalid, format!("{code} is not in the folder. It is the code this mod runs: build it, copy it there and try again")).with("path", code.clone()));
    }
    // A repository folder can hold secrets that are not part of the mod. Rather than publish a private key or token
    // by accident, refuse the build and name the file; the creator removes it or leaves it out of the build on purpose.
    if let Some((name, why)) = files.iter().find_map(|(n, p)| secret_reason(n, p).map(|w| (n.clone(), w))) {
        return Err(AppError::new(ErrorCode::Unsafe, format!("{name} looks like {why} and would be published in the pack; remove it from the folder or leave it out of the build")).with("path", name));
    }

    // A clone without Git LFS holds small text stubs instead of the real files; a pack of those installs and then does nothing.
    if let Some((name, _)) = files.iter().find(|(_, p)| is_lfs_stub(p)) {
        return Err(AppError::new(ErrorCode::Invalid, format!("{name} is only a Git LFS pointer, not the real file; run \"git lfs pull\" in the folder and build again")).with("path", name.clone()));
    }

    let Some(pack) = zip_files(&files, &HashSet::new(), max)? else { return Ok(None) };
    let blank = too_compressed(&pack)?;
    if blank.is_empty() { Ok(Some(pack)) } else { zip_files(&files, &blank, max) }
}

/// The zip being written, and how long it is by now: the zip library gives no look at it before the end.
struct Counted {
    zip: Cursor<Vec<u8>>,
    len: Rc<Cell<u64>>,
}

impl Write for Counted {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.zip.write(buf)?;
        self.len.set(self.zip.get_ref().len() as u64);
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl std::io::Seek for Counted {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        self.zip.seek(pos)
    }
}

/// The files as a zip, those in `stored` without compression. `None` when it gets larger than `max`: no further file is read then.
fn zip_files(files: &[(String, std::path::PathBuf)], stored: &HashSet<String>, max: u64) -> Result<Option<Vec<u8>>, AppError> {
    let opts = SimpleFileOptions::default().last_modified_time(DateTime::default()).unix_permissions(0o644);
    let len = Rc::new(Cell::new(0));
    let mut zip = ZipWriter::new(Counted { zip: Cursor::new(Vec::new()), len: Rc::clone(&len) });
    for (name, path) in files {
        if len.get() > max {
            return Ok(None);
        }
        let opts = if stored.contains(name) {
            opts.compression_method(CompressionMethod::Stored)
        } else {
            opts.compression_method(CompressionMethod::Deflated).compression_level(Some(6))
        };
        zip.start_file(name, opts).map_err(io_err)?;
        // whole, not in pieces: the packed bytes depend on that, and the same folder has to give the same pack with every version
        let bytes = fs::read(path).map_err(|e| {
            let e = AppError::from(e);
            AppError { message: format!("{name}: {}", e.message), ..e } // held by another program, or gone since the folder was listed
        })?;
        zip.write_all(&bytes)?;
    }
    let pack = zip.finish().map_err(io_err)?.zip.into_inner();
    Ok((pack.len() as u64 <= max).then_some(pack))
}

/// The files that make the pack look like a zip bomb to the server and the launcher, such as an all-black texture.
fn too_compressed(pack: &[u8]) -> Result<HashSet<String>, AppError> {
    let max = Limits::default().max_ratio;
    let mut zip = zip::ZipArchive::new(Cursor::new(pack)).map_err(io_err)?;
    let mut entries = Vec::new();
    for i in 0..zip.len() {
        let e = zip.by_index_raw(i).map_err(io_err)?;
        entries.push((e.name().map_err(io_err)?.into_owned(), e.size(), e.compressed_size().max(1)));
    }
    let (size, packed) = entries.iter().fold((0, 0), |(s, p), e| (s + e.1, p + e.2));
    let whole = size >= RATIO_MIN_SIZE && size / packed.max(1) > max;
    Ok(entries.into_iter().filter(|(_, size, packed)| (whole || *size >= RATIO_MIN_SIZE) && size / packed > max).map(|e| e.0).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::{extract, read_manifest};
    use hz_kernel::CancelToken;

    const MANIFEST: &str = r#"{"ident":"aa/bb","title":"T","rev":"1.0.0","blurb":"By HorizonMods","credits":[{"who":"X","role":"r"}],
        "licence":"MIT","class":"asset","target":{"game":"horizon","builds":["1.0"]},"place":[{"src":"d/","dest":"game:/horizon/d/"}]}"#;

    fn folder() -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join("pack.json"), MANIFEST).unwrap();
        fs::create_dir(t.path().join("d")).unwrap();
        fs::write(t.path().join("d/b.txt"), "bbb").unwrap();
        fs::write(t.path().join("d/a.txt"), "aaa").unwrap();
        t
    }

    #[test]
    fn a_field_written_twice_is_refused() {
        let t = folder();
        for (old, new) in [(r#""rev":"1.0.0""#, r#""rev":"1.0.0","rev":"1.0.0""#), (r#""src":"d/""#, r#""src":"x/","src":"d/""#)] {
            fs::write(t.path().join("pack.json"), MANIFEST.replace(old, new)).unwrap();
            let e = build_pack(t.path()).unwrap_err();
            assert!(e.message.contains("duplicate field"), "{e}");
        }
    }

    #[test]
    fn a_pack_that_gets_too_large_is_given_up_early() {
        let t = folder();
        let whole = build_pack(t.path()).unwrap();
        assert_eq!(build_pack_up_to(t.path(), &[], whole.len() as u64).unwrap().as_ref(), Some(&whole));
        // wherever the limit falls: inside a file, between two, or in the list at the end
        for max in 0..whole.len() as u64 {
            assert_eq!(build_pack_up_to(t.path(), &[], max).unwrap(), None, "{max}");
        }
        // numbers in a row do not get small, and the file behind them would take the longest
        let noise: Vec<u8> = (0..400_000u32).flat_map(|n| n.wrapping_mul(2_654_435_761).to_le_bytes()).collect();
        fs::write(t.path().join("d/noise"), &noise).unwrap();
        assert_eq!(build_pack_up_to(t.path(), &[], 100_000).unwrap(), None);
        assert_eq!(zip_files(&[("a".into(), t.path().join("d/noise")), ("b".into(), t.path().join("not there"))], &HashSet::new(), 100_000).unwrap(), None, "the next file is not even opened");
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
    fn blank_files_are_stored_so_that_the_pack_can_be_installed() {
        let opens = |t: &tempfile::TempDir| extract(Cursor::new(&build_pack(t.path()).unwrap()), tempfile::tempdir().unwrap().path(), &Limits::default(), &CancelToken::new());
        let t = folder();
        fs::write(t.path().join("d/black.dds"), vec![0; 512 * 1024]).unwrap();
        assert_eq!(opens(&t).unwrap().files, 4);
        assert_eq!(build_pack(t.path()).unwrap(), build_pack(t.path()).unwrap());

        // small ones are looked at together
        let t = folder();
        for i in 0..40 {
            fs::write(t.path().join(format!("d/{i}.dds")), vec![0; 60_000]).unwrap();
        }
        let pack = build_pack(t.path()).unwrap();
        assert!(pack.len() * 200 > 40 * 60_000 && too_compressed(&pack).unwrap().is_empty());
    }

    #[test]
    fn left_out_files_and_folders_stay_out_and_the_manifest_is_never_one_of_them() {
        let t = folder();
        fs::create_dir(t.path().join("notes")).unwrap();
        fs::write(t.path().join("notes/todo.txt"), "x").unwrap();
        fs::write(t.path().join("README.md"), "x").unwrap();
        let names = |bytes: &[u8]| -> Vec<String> { let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap(); (0..z.len()).map(|i| z.by_index(i).unwrap().name().unwrap().to_string()).collect() };
        assert_eq!(names(&build_pack(t.path()).unwrap()).len(), 5);
        let got = names(&build_pack_excluding(t.path(), &["notes/".to_owned(), "README.md".to_owned()]).unwrap());
        assert_eq!(got, ["d/a.txt", "d/b.txt", "pack.json"]);
        assert!(is_excluded("notes/todo.txt", &["notes".to_owned()]) && !is_excluded("notes2/x", &["notes".to_owned()]), "a folder name is not a prefix of its neighbours");
        assert!(build_pack_excluding(t.path(), &["pack.json".to_owned()]).is_err());
        assert!(build_pack_excluding(t.path(), &["../x".to_owned()]).is_err());
    }

    #[test]
    fn a_lfs_pointer_or_a_rule_for_nothing_is_refused() {
        let t = folder();
        fs::write(t.path().join("d/a.txt"), "version https://git-lfs.github.com/spec/v1\noid sha256:00\nsize 9\n").unwrap();
        assert!(build_pack(t.path()).unwrap_err().to_string().contains("d/a.txt"));
        let t = folder();
        let mut m: serde_json::Value = serde_json::from_slice(&fs::read(t.path().join("pack.json")).unwrap()).unwrap();
        m["place"] = serde_json::json!([{ "src": "nowhere/", "dest": "game:/horizon/x/" }]);
        fs::write(t.path().join("pack.json"), m.to_string()).unwrap();
        assert!(build_pack(t.path()).unwrap_err().to_string().contains("nowhere"));
    }

    #[test]
    fn the_git_file_of_a_submodule_stays_out_of_the_pack() {
        let t = folder();
        let plain = build_pack(t.path()).unwrap();
        fs::write(t.path().join(".git"), "gitdir: C:/Users/Some Name/mod/.git/modules/x\n").unwrap();
        assert!(build_pack(t.path()).unwrap() == plain);
    }

    #[test]
    #[cfg(windows)]
    fn a_file_another_program_holds_is_named() {
        let t = folder();
        let _held = std::os::windows::fs::OpenOptionsExt::share_mode(fs::OpenOptions::new().read(true), 0).open(t.path().join("d/b.txt")).unwrap();
        let e = build_pack(t.path()).unwrap_err();
        assert!(e.code == ErrorCode::Io && e.message.starts_with("d/b.txt: another program is using it"), "{}", e.message);
    }

    #[test]
    fn a_private_key_or_secret_is_refused_unless_it_is_left_out() {
        let t = folder();
        // An SSH private key sitting in the repo would be packed: refuse, but let the creator leave it out on purpose.
        fs::write(t.path().join("id_ed25519"), "x").unwrap();
        assert!(build_pack(t.path()).is_err());
        assert!(build_pack_excluding(t.path(), &["id_ed25519".to_owned()]).is_ok());
        fs::remove_file(t.path().join("id_ed25519")).unwrap();
        // A PEM private key under any name is caught by its header; a certificate (public) is fine.
        fs::write(t.path().join("creds"), "-----BEGIN OPENSSH PRIVATE KEY-----\nabcd\n").unwrap();
        assert!(build_pack(t.path()).is_err());
        fs::write(t.path().join("creds"), "-----BEGIN CERTIFICATE-----\nabcd\n").unwrap();
        assert!(build_pack(t.path()).is_ok());
        fs::remove_file(t.path().join("creds")).unwrap();
        // `.env` is refused; the committed example is not.
        fs::write(t.path().join(".env"), "TOKEN=secret").unwrap();
        assert!(build_pack(t.path()).is_err());
        fs::remove_file(t.path().join(".env")).unwrap();
        fs::write(t.path().join(".env.example"), "TOKEN=").unwrap();
        assert!(build_pack(t.path()).is_ok());
    }

    #[test]
    fn leaving_out_everything_a_rule_installs_is_refused() {
        let t = folder();
        let err = build_pack_excluding(t.path(), &["d".to_owned()]).unwrap_err();
        assert_eq!(err.code, ErrorCode::Invalid);
        assert!(err.message.contains("d/"), "{}", err.message);
        // one file of the folder may go as long as the rule still has something to install
        assert!(build_pack_excluding(t.path(), &["d/a.txt".to_owned()]).is_ok());
    }

    #[test]
    fn a_plugin_whose_code_is_not_in_the_folder_is_refused() {
        let t = folder();
        let sha = "a".repeat(64);
        let plugin = format!(
            r#""schema":2,"class":"plugin","permissions":["memory.read"],"entry":[{{"file":"d/p.dll","kind":"pulse"}}],"source":{{"repo":"https://github.com/x/y","commit":"{}",
            "build":{{"toolchain":"rustc","command":"cargo build","reproducible":true,"outputs":[{{"file":"d/p.dll","sha256":"{sha}"}}]}}}}"#,
            "b".repeat(40)
        );
        let text = MANIFEST.replace(r#""class":"asset""#, &plugin);
        assert!(validate(&serde_json::from_str(&text).unwrap()).is_ok());
        fs::write(t.path().join("pack.json"), text).unwrap();
        let err = build_pack(t.path()).unwrap_err();
        assert!(err.message.contains("d/p.dll is not in the folder"), "{}", err.message);
        fs::write(t.path().join("d/p.dll"), "MZ").unwrap();
        assert!(build_pack(t.path()).is_ok());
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
