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

fn collect(dir: &Path, prefix: &str, exclude: &[String], out: &mut Vec<(String, std::path::PathBuf)>) -> Result<(), AppError> {
    for e in fs::read_dir(dir)? {
        let e = e?;
        let name = e.file_name().into_string().map_err(|_| AppError::new(ErrorCode::Invalid, "non-UTF-8 file name"))?;
        let rel = format!("{prefix}{name}");
        let ty = e.file_type()?;
        // History and earlier packs are not content: without this a repository root would pack its own .git and packs/.
        if (ty.is_dir() && matches!(name.as_str(), ".git" | "node_modules")) || (ty.is_file() && name.to_ascii_lowercase().ends_with(".hzpack")) {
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

/// Refuses what no player could use: a file installed where another rule needs a folder, which stops every launch, and code of
/// the mod that another rule puts a different file over, so it never runs. The server refuses the same.
fn can_be_installed(m: &crate::PackManifest, files: &[(String, std::path::PathBuf)]) -> Result<(), AppError> {
    // where each file ends up, as the launcher works it out: the last rule for a place wins. With "/" as the lowest letter a
    // file is directly followed by what would lie in a folder of its name.
    let mut installed = std::collections::BTreeMap::new();
    for p in &m.place {
        let Some(dest) = p.dest.as_deref() else { continue };
        let (src, into) = (p.src.trim_end_matches('/'), dest.trim_end_matches('/'));
        for (name, _) in files {
            let to = match name.strip_prefix(src) {
                Some("") if dest.ends_with('/') => format!("{into}/{}", name.rsplit('/').next().unwrap_or(name)),
                Some("") => into.to_owned(),
                Some(rest) if rest.starts_with('/') => format!("{into}{rest}"),
                _ => continue,
            };
            installed.insert(to.to_lowercase().replace('/', "\0"), (to, name.as_str()));
        }
    }
    let refuse = |message: String, path: &str| Err(AppError::new(ErrorCode::Invalid, message).with("path", path));
    for ((file, (to, name)), (next, (_, other))) in installed.iter().zip(installed.iter().skip(1)) {
        if next.strip_prefix(file.as_str()).is_some_and(|rest| rest.starts_with('\0')) {
            return refuse(format!("pack.json installs {name} as the file {to}, but {other} needs a folder of that name. Nobody could play with the mod: change one of the two rules"), name);
        }
    }
    for code in m.entry.iter().map(|e| &e.file).chain(m.launch.iter().map(|l| &l.exe)) {
        if !installed.values().any(|(_, name)| name == code) {
            return refuse(format!("{code} is the code this mod runs, but pack.json installs another file in its place, so it would never run. Change one of the two rules"), code);
        }
    }
    Ok(())
}

/// Like `build_pack`, but the files and folders named in `exclude` (paths inside the folder) stay out of the pack. `pack.json` cannot be left out,
/// and a left-out file must not be one the manifest still relies on: every `place` rule that has files in the folder keeps at least one, and every `entry` and the launch program are in the pack.
pub fn build_pack_excluding(folder: &Path, exclude: &[String]) -> Result<Vec<u8>, AppError> {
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
    can_be_installed(&parsed, &files)?;
    // A repository folder can hold secrets that are not part of the mod. Rather than publish a private key or token
    // by accident, refuse the build and name the file; the creator removes it or leaves it out of the build on purpose.
    if let Some((name, why)) = files.iter().find_map(|(n, p)| secret_reason(n, p).map(|w| (n.clone(), w))) {
        return Err(AppError::new(ErrorCode::Unsafe, format!("{name} looks like {why} and would be published in the pack; remove it from the folder or leave it out of the build")).with("path", name));
    }

    // A clone without Git LFS holds small text stubs instead of the real files; a pack of those installs and then does nothing.
    if let Some((name, _)) = files.iter().find(|(_, p)| is_lfs_stub(p)) {
        return Err(AppError::new(ErrorCode::Invalid, format!("{name} is only a Git LFS pointer, not the real file; run \"git lfs pull\" in the folder and build again")).with("path", name.clone()));
    }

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
    fn a_pack_nobody_could_play_with_is_refused() {
        let t = folder();
        fs::write(t.path().join("one.dll"), "MZ").unwrap();
        fs::write(t.path().join("two.txt"), "x").unwrap();
        let build = |place: serde_json::Value, code: bool| {
            let mut m: serde_json::Value = serde_json::from_str(MANIFEST).unwrap();
            m["place"] = place;
            if code {
                m["class"] = "plugin".into();
                m["entry"] = serde_json::json!([{ "file": "one.dll", "kind": "pulse" }]);
            }
            fs::write(t.path().join("pack.json"), m.to_string()).unwrap();
            build_pack(t.path()).map_err(|e| e.message)
        };
        let rule = |src: &str, dest: &str| serde_json::json!({ "src": src, "dest": format!("game:/horizon/{dest}") });

        // a file where another rule, or a file of a folder, needs a folder
        for place in [[rule("two.txt", "x"), rule("one.dll", "X/y")], [rule("d/", "x"), rule("two.txt", "x/A.txt/b")]] {
            assert!(build(place.into(), false).unwrap_err().contains("needs a folder of that name"));
        }
        // "x y" sorts between "x" and "x/y" and must not hide them from each other
        assert!(build(serde_json::json!([rule("two.txt", "x"), rule("d/a.txt", "x y"), rule("one.dll", "x/y")]), false).is_err());
        assert!(build(serde_json::json!([rule("two.txt", "x"), rule("one.dll", "xy/z")]), false).is_ok());

        // another file over the code; over anything else it is an override, which may be meant
        assert!(build(serde_json::json!([rule("one.dll", "plugins/"), rule("two.txt", "plugins/ONE.dll")]), true).unwrap_err().starts_with("one.dll is the code this mod runs"));
        assert!(build(serde_json::json!([rule("two.txt", "plugins/one.dll"), rule("one.dll", "plugins/")]), true).is_ok());
        assert!(build(serde_json::json!([rule("d/", "x"), rule("two.txt", "x/a.txt")]), false).is_ok());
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
