use crate::plan::PlanMod;
use crate::{ApplyError, IoContext, Result, SafePath};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const MAX_ENTRIES: usize = 50_000;
/// The pack builder's default (hz-pack): no pack it makes is larger unpacked.
const MAX_TOTAL_BYTES: u64 = 8 << 30;
const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;
/// The same limits as the pack builder (hz-pack) and the server's upload check: an entry of at least 64 KiB may not
/// expand to more than 200 times its compressed size. Tiny entries can legitimately compress extremely well. The whole
/// archive is held to the same ratio, so many small entries that each stay under 64 KiB can't add up to a bomb.
const RATIO_MIN_SIZE: u64 = 64 * 1024;
const MAX_RATIO: u64 = 200;
/// How the folder of a pack that is still being unpacked begins, and the one of the copy it takes the place of (that one ends in
/// `-old`). One left from before the program started belongs to an unpack that was cut off.
pub const UNPACKING: &str = ".tmp-";
const DEST_ROOT: &str = "game:/horizon/";
const GAME_SUBDIR: &str = "horizon";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceRule {
    pub src: SafePath,
    /// Game-relative target (`horizon/...`); `None` means the file only ships inside the pack.
    pub dest: Option<SafePath>,
    /// The manifest wrote `dest` with a trailing slash: a file source lands inside it under its own name.
    pub dest_dir: bool,
}

/// A hook pack's way to start the game: the installed (game-relative) file to run and its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub exe: SafePath,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub ident: String,
    pub rev: Version,
    pub needs: Vec<String>,
    pub place: Vec<PlaceRule>,
    pub launch: Option<Launch>,
}

#[derive(Deserialize)]
struct RawLaunch {
    exe: String,
    #[serde(default)]
    args: Vec<String>,
}

#[derive(Deserialize)]
struct RawNeed {
    ident: String,
}

#[derive(Deserialize)]
struct RawPlace {
    src: String,
    dest: Option<String>,
}

#[derive(Deserialize)]
struct RawManifest {
    ident: String,
    rev: String,
    #[serde(default)]
    needs: Vec<RawNeed>,
    #[serde(default)]
    place: Vec<RawPlace>,
    #[serde(default)]
    launch: Option<RawLaunch>,
}

fn valid_ident(s: &str) -> bool {
    let part = |p: &str, max: usize| {
        let mut cs = p.chars();
        (2..=max).contains(&p.len())
            && cs.next().is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            && cs.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    };
    s.split_once('/').is_some_and(|(a, b)| part(a, 39) && part(b, 49))
}

impl Manifest {
    /// Only the fields needed to deploy; full schema validation belongs to hz-pack.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let raw: RawManifest = serde_json::from_slice(bytes).map_err(|e| ApplyError::Invalid(format!("pack.json: {e}")))?;
        if !valid_ident(&raw.ident) {
            return Err(ApplyError::Invalid(format!("ident {:?}", raw.ident)));
        }
        let rev = Version::parse(&raw.rev).map_err(|e| ApplyError::Invalid(format!("rev {:?}: {e}", raw.rev)))?;
        let mut needs = Vec::new();
        for n in raw.needs {
            if !valid_ident(&n.ident) {
                return Err(ApplyError::Invalid(format!("need {:?}", n.ident)));
            }
            needs.push(n.ident);
        }
        let mut place = Vec::new();
        for p in raw.place {
            let src = SafePath::parse(&p.src)?;
            let dest_dir = p.dest.as_deref().is_some_and(|d| d.ends_with('/'));
            let dest = match p.dest {
                None => None,
                Some(d) => {
                    let tail = d.strip_prefix(DEST_ROOT).ok_or_else(|| ApplyError::Unsafe(d.clone()))?;
                    Some(SafePath::parse(GAME_SUBDIR)?.join(&SafePath::parse(tail)?))
                }
            };
            place.push(PlaceRule { src, dest, dest_dir });
        }
        let launch = match raw.launch {
            None => None,
            Some(l) => {
                let src = SafePath::parse(&l.exe)?;
                // shortcut: the loader is one named file, not a file inside a placed folder
                let rule = place.iter().find(|r| r.src == src && r.dest.is_some()).ok_or_else(|| ApplyError::Invalid(format!("launch.exe {:?} is not placed", l.exe)))?;
                let dest = rule.dest.clone().ok_or_else(|| ApplyError::Invalid("launch.exe has no destination".into()))?;
                let exe = if rule.dest_dir { dest.join(&SafePath::parse(src.file_name())?) } else { dest };
                Some(Launch { exe, args: l.args })
            }
        };
        Ok(Self { ident: raw.ident, rev, needs, place, launch })
    }
}

#[derive(Debug, Clone)]
pub struct StagedPack {
    pub dir: PathBuf,
    pub manifest: Manifest,
}

impl StagedPack {
    pub fn open(dir: &Path) -> Result<Self> {
        let bytes = fs::read(dir.join("pack.json")).ctx(|| format!("read pack.json in {}", dir.display()))?;
        Ok(Self { dir: dir.to_path_buf(), manifest: Manifest::parse(&bytes)? })
    }

    pub fn to_plan_mod(&self) -> PlanMod {
        PlanMod {
            ident: self.manifest.ident.clone(),
            rev: self.manifest.rev.to_string(),
            staged: self.dir.clone(),
            place: self.manifest.place.clone(),
            needs: self.manifest.needs.clone(),
        }
    }
}

pub(crate) fn sha256_of(path: &Path) -> Result<String> {
    let mut f = File::open(path).ctx(|| format!("open {}", path.display()))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).ctx(|| format!("read {}", path.display()))?;
        if n == 0 {
            return Ok(hex::encode(h.finalize()));
        }
        h.update(&buf[..n]);
    }
}

fn zip_err(e: zip::result::ZipError) -> ApplyError {
    ApplyError::Invalid(format!("archive: {e}"))
}

/// Extracts a `.hzpack` into `<staging_root>/<author>__<slug>@<rev>`. Idempotent: an existing
/// staged copy is reused. Extraction goes to a temp dir first and is renamed into place, so a
/// crash never leaves a half-extracted staged pack under its final name.
pub fn stage(pack: &Path, staging_root: &Path, expect_sha256: Option<&str>) -> Result<StagedPack> {
    stage_inner(pack, staging_root, expect_sha256, false)
}

/// Like `stage`, but a copy already staged under the same name is reused only when it holds exactly this archive's files.
/// Otherwise it is replaced, once the new copy is complete. For a pack from anywhere (a file on this PC): the copy there may
/// come from another file of the same version, or have changed on disk, and must not pass for this one.
pub fn stage_exact(pack: &Path, staging_root: &Path) -> Result<StagedPack> {
    stage_inner(pack, staging_root, None, true)
}

fn stage_inner(pack: &Path, staging_root: &Path, expect_sha256: Option<&str>, exact: bool) -> Result<StagedPack> {
    if let Some(want) = expect_sha256
        && !sha256_of(pack)?.eq_ignore_ascii_case(want)
    {
        return Err(ApplyError::Invalid("pack sha-256 does not match".into()));
    }
    let mut zip = zip::ZipArchive::new(File::open(pack).ctx(|| format!("open {}", pack.display()))?).map_err(zip_err)?;
    if zip.len() > MAX_ENTRIES {
        return Err(ApplyError::Invalid(format!("archive has more than {MAX_ENTRIES} entries")));
    }

    // Validate every entry before writing anything.
    let mut seen = HashSet::new();
    let (mut total, mut packed) = (0u64, 0u64);
    let mut names = Vec::new();
    for i in 0..zip.len() {
        let f = zip.by_index_raw(i).map_err(zip_err)?;
        let name = f.name().map_err(zip_err)?.into_owned();
        let path = SafePath::parse(&name)?;
        if f.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000) {
            return Err(ApplyError::UnsafeContent(format!("{name} is a link, which a pack may not contain")));
        }
        if !seen.insert(path.fold_case()) {
            return Err(ApplyError::Invalid(format!("duplicate entry {}", name)));
        }
        if f.size() >= RATIO_MIN_SIZE && f.size() / f.compressed_size().max(1) > MAX_RATIO {
            return Err(ApplyError::UnsafeContent(format!("{name} expands to {} times its packed size, the pattern of a zip bomb", f.size() / f.compressed_size().max(1))));
        }
        total = total.saturating_add(f.size());
        packed = packed.saturating_add(f.compressed_size());
        if total > MAX_TOTAL_BYTES {
            return Err(ApplyError::Invalid("archive is too large when extracted".into()));
        }
        names.push((i, path, f.is_dir()));
    }
    if total >= RATIO_MIN_SIZE && total / packed.max(1) > MAX_RATIO {
        return Err(ApplyError::UnsafeContent(format!("the pack expands to {} times its packed size, the pattern of a zip bomb", total / packed.max(1))));
    }

    let manifest_idx = names.iter().find(|(_, p, d)| !d && p.as_str() == "pack.json").map(|(i, ..)| *i);
    let manifest_idx = manifest_idx.ok_or_else(|| ApplyError::Invalid("pack.json missing".into()))?;
    let mut manifest_bytes = Vec::new();
    zip.by_index(manifest_idx).map_err(zip_err)?.take(MAX_MANIFEST_BYTES + 1).read_to_end(&mut manifest_bytes).ctx(|| "read pack.json".into())?;
    if manifest_bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(ApplyError::Invalid("pack.json is too large".into()));
    }
    let manifest = Manifest::parse(&manifest_bytes)?;
    for rule in &manifest.place {
        let (s, prefix) = (rule.src.as_str(), format!("{}/", rule.src.as_str()));
        if !names.iter().any(|(_, p, _)| p.as_str() == s || p.as_str().starts_with(&prefix)) {
            return Err(ApplyError::Invalid(format!("place source {s} is not in the pack")));
        }
    }

    let final_dir = staging_root.join(format!("{}@{}", manifest.ident.replace('/', "__"), manifest.rev));
    let replace = final_dir.is_dir();
    if replace && (!exact || holds_exactly(&mut zip, &names, &final_dir)?) {
        return StagedPack::open(&final_dir);
    }
    fs::create_dir_all(staging_root).ctx(|| format!("create {}", staging_root.display()))?;
    // The clock alone is too coarse: two packs unpacked at the same moment would get one folder.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let tmp_name = format!("{UNPACKING}{}-{now}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    let tmp = staging_root.join(&tmp_name);
    fs::create_dir(&tmp).ctx(|| format!("create {}", tmp.display()))?;
    if let Err(e) = extract(&mut zip, &names, &tmp) {
        let _ = fs::remove_dir_all(&tmp);
        return Err(e);
    }
    // The copy being replaced moves aside only now that the new one is complete; if it can't (in use), nothing changes.
    let old = staging_root.join(format!("{tmp_name}-old"));
    if replace && let Err(source) = fs::rename(&final_dir, &old) {
        let _ = fs::remove_dir_all(&tmp);
        return Err(ApplyError::Io { what: format!("replace the staged copy in {}", final_dir.display()), source });
    }
    if let Err(source) = fs::rename(&tmp, &final_dir) {
        let _ = fs::remove_dir_all(&tmp);
        if replace {
            let _ = fs::rename(&old, &final_dir);
            return Err(ApplyError::Io { what: format!("move staged pack to {}", final_dir.display()), source });
        }
        // Another process may have staged the same pack meanwhile; that is fine.
        if !final_dir.is_dir() {
            return Err(ApplyError::Io { what: format!("move staged pack to {}", final_dir.display()), source });
        }
    }
    if replace {
        let _ = fs::remove_dir_all(&old);
    }
    StagedPack::open(&final_dir)
}

/// Whether `dir` holds exactly the archive's files, byte for byte: none missing, changed or added, and nothing but plain
/// files and folders.
fn holds_exactly(zip: &mut zip::ZipArchive<File>, names: &[(usize, SafePath, bool)], dir: &Path) -> Result<bool> {
    fn count_files(dir: &Path) -> std::io::Result<usize> {
        let mut n = 0;
        for e in fs::read_dir(dir)? {
            let (e, ty) = e.and_then(|e| e.file_type().map(|t| (e, t)))?;
            if ty.is_dir() {
                n += count_files(&e.path())?;
            } else if ty.is_file() {
                n += 1;
            } else {
                return Err(std::io::Error::other("a link"));
            }
        }
        Ok(n)
    }
    let files: Vec<_> = names.iter().filter(|(_, _, is_dir)| !is_dir).collect();
    if count_files(dir).ok() != Some(files.len()) {
        return Ok(false);
    }
    for (i, path, _) in files {
        let on_disk = path.join_to(dir);
        let entry = zip.by_index(*i).map_err(zip_err)?;
        let declared = entry.size();
        if !fs::symlink_metadata(&on_disk).is_ok_and(|m| m.is_file() && m.len() == declared) {
            return Ok(false);
        }
        // The header's size can lie; never read more than it declared.
        let mut entry = entry.take(declared + 1);
        let (mut h, mut buf, mut read) = (Sha256::new(), vec![0u8; 64 * 1024], 0u64);
        loop {
            let n = entry.read(&mut buf).ctx(|| format!("read {}", path.as_str()))?;
            if n == 0 {
                break;
            }
            read += n as u64;
            h.update(&buf[..n]);
        }
        if read != declared || hex::encode(h.finalize()) != sha256_of(&on_disk)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn extract(zip: &mut zip::ZipArchive<File>, names: &[(usize, SafePath, bool)], dest: &Path) -> Result<()> {
    for (i, path, is_dir) in names {
        let target = path.join_to(dest);
        if *is_dir {
            fs::create_dir_all(&target).ctx(|| format!("create {}", target.display()))?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).ctx(|| format!("create {}", parent.display()))?;
        }
        let entry = zip.by_index(*i).map_err(zip_err)?;
        let declared = entry.size();
        // Always a new file: never truncate or write through anything already there.
        let mut out = fs::OpenOptions::new().write(true).create_new(true).open(&target).ctx(|| format!("create {}", target.display()))?;
        // The header's size can lie; never write more than it declared.
        let copied = std::io::copy(&mut entry.take(declared + 1), &mut out).ctx(|| format!("extract {}", path.as_str()))?;
        if copied != declared {
            return Err(ApplyError::Invalid(format!("{} does not match its declared size", path.as_str())));
        }
        out.flush().ctx(|| format!("flush {}", target.display()))?;
        out.sync_all().ctx(|| format!("sync {}", target.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pack_that_expands_like_a_zip_bomb_is_refused_before_anything_is_written() {
        let t = tempfile::tempdir().unwrap();
        let pack = t.path().join("bomb.hzpack");
        let mut w = zip::ZipWriter::new(File::create(&pack).unwrap());
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        w.start_file("pack.json", opts).unwrap();
        w.write_all(br#"{"schema":1,"ident":"ann/bomb","rev":"1.0.0","place":[{"src":"files","dest":"game:/horizon/x"}]}"#).unwrap();
        w.start_file("files/zeros.bin", opts).unwrap();
        w.write_all(&vec![0u8; 8 * 1024 * 1024]).unwrap();
        w.finish().unwrap();
        let staging = t.path().join("staging");
        let err = stage(&pack, &staging, None).unwrap_err().to_string();
        assert!(err.contains("zip bomb") && !err.contains("unsafe path"), "{err}");
        assert!(!staging.join("ann__bomb@1.0.0").exists());
    }

    #[test]
    fn many_small_entries_that_add_up_to_a_bomb_are_refused() {
        let t = tempfile::tempdir().unwrap();
        let pack = t.path().join("bomb.hzpack");
        let mut w = zip::ZipWriter::new(File::create(&pack).unwrap());
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        w.start_file("pack.json", opts).unwrap();
        w.write_all(br#"{"schema":1,"ident":"ann/bomb","rev":"1.0.0","place":[{"src":"files","dest":"game:/horizon/x"}]}"#).unwrap();
        for n in 0..40 {
            // each under the 64 KiB the per-entry ratio starts at
            w.start_file(format!("files/{n}.bin"), opts).unwrap();
            w.write_all(&vec![0u8; 60 * 1024]).unwrap();
        }
        w.finish().unwrap();
        let staging = t.path().join("staging");
        let err = stage(&pack, &staging, None).unwrap_err().to_string();
        assert!(err.starts_with("the pack expands to") && err.contains("zip bomb"), "{err}");
        assert!(!staging.join("ann__bomb@1.0.0").exists());
    }

    #[test]
    fn one_file_staged_by_many_at_the_same_moment_is_staged_once() {
        let t = TempGame::new();
        let file = t.staging.join("in/a.hzpack");
        pack().build_hzpack(&file);
        for round in 0..30 {
            let staging = t.staging.join(round.to_string());
            let go = std::sync::Barrier::new(8);
            std::thread::scope(|s| {
                for _ in 0..8 {
                    s.spawn(|| {
                        go.wait();
                        stage(&file, &staging, None).unwrap();
                    });
                }
            });
            assert_eq!(fs::read_dir(&staging).unwrap().count(), 1, "nothing half-made is left");
        }
    }

    #[test]
    fn stage_exact_reuses_only_a_copy_that_is_exactly_this_archive() {
        let t = TempGame::new();
        let (first, other) = (t.staging.join("in/a.hzpack"), t.staging.join("in/b.hzpack"));
        pack().build_hzpack(&first);
        PackFolder::new("alice/cool-mod", "1.2.0").file("bin/a.dll", b"BBB").place("bin/", Some("game:/horizon/plugins/")).build_hzpack(&other);
        let dir = stage(&first, &t.staging, None).unwrap().dir;

        // the same archive again: the copy is kept as it is
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(9);
        File::options().write(true).open(dir.join("pack.json")).unwrap().set_modified(old).unwrap();
        stage_exact(&first, &t.staging).unwrap();
        assert_eq!(fs::metadata(dir.join("pack.json")).unwrap().modified().unwrap(), old, "reused");

        // another file of the same version replaces it
        let s = stage_exact(&other, &t.staging).unwrap();
        assert_eq!(s.dir, dir);
        assert_eq!(fs::read(dir.join("bin/a.dll")).unwrap(), b"BBB");
        assert!(!dir.join("docs").exists(), "nothing of the old copy is left");

        // so does a copy changed on disk, or with a file added
        fs::write(dir.join("bin/a.dll"), b"XXX").unwrap();
        stage_exact(&other, &t.staging).unwrap();
        assert_eq!(fs::read(dir.join("bin/a.dll")).unwrap(), b"BBB");
        fs::write(dir.join("bin/extra.dll"), b"MZ").unwrap();
        stage_exact(&other, &t.staging).unwrap();
        assert!(!dir.join("bin/extra.dll").exists());
        let left = fs::read_dir(&t.staging).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().starts_with(".tmp")).count();
        assert_eq!(left, 0, "no temporary folder is left");
    }
    use hz_bench::{PackFolder, TempGame};

    fn pack() -> PackFolder {
        PackFolder::new("alice/cool-mod", "1.2.0")
            .file("bin/a.dll", b"AAA")
            .file("docs/readme.txt", b"doc")
            .place("bin/", Some("game:/horizon/plugins/"))
            .place("docs/readme.txt", None)
    }

    #[test]
    fn stages_and_is_idempotent() {
        let t = TempGame::new();
        let file = t.staging.join("in/a.hzpack");
        pack().build_hzpack(&file);
        let s = stage(&file, &t.staging, None).unwrap();
        assert!(s.dir.ends_with("alice__cool-mod@1.2.0"));
        assert_eq!(fs::read(s.dir.join("bin/a.dll")).unwrap(), b"AAA");
        assert_eq!(s.manifest.place[0].dest.as_ref().unwrap().as_str(), "horizon/plugins");
        assert!(s.manifest.place[1].dest.is_none());
        fs::write(s.dir.join("marker"), "x").unwrap();
        let again = stage(&file, &t.staging, None).unwrap();
        assert!(again.dir.join("marker").exists(), "second stage reused the first");
        let tmps = fs::read_dir(&t.staging).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().starts_with(".tmp")).count();
        assert_eq!(tmps, 0);
    }

    #[test]
    fn checks_expected_hash() {
        let t = TempGame::new();
        let file = t.staging.join("in/a.hzpack");
        pack().build_hzpack(&file);
        assert!(stage(&file, &t.staging, Some(&"0".repeat(64))).is_err());
        let good = sha256_of(&file).unwrap();
        stage(&file, &t.staging, Some(&good)).unwrap();
    }

    #[test]
    fn rejects_hostile_archives() {
        for bad in ["../evil.dll", "/abs.dll", "C:/win.dll", "a\\b.dll", "bin/../../x", "x:stream"] {
            let t = TempGame::new();
            let file = t.staging.join("in/a.hzpack");
            pack().build_zip(&file, &[(bad, b"x")]);
            assert!(matches!(stage(&file, &t.staging, None), Err(ApplyError::Unsafe(_))), "{bad}");
            assert!(!t.staging.join("alice__cool-mod@1.2.0").exists());
        }
    }

    #[test]
    fn rejects_bad_manifests() {
        let t = TempGame::new();
        let file = t.staging.join("in/a.hzpack");
        for p in [
            PackFolder::new("Bad Ident", "1.0.0"),
            PackFolder::new("ann/bc", "not-semver"),
            PackFolder::new("ann/bc", "1.0.0").place("x", Some("game:/horizon/../x")),
            PackFolder::new("ann/bc", "1.0.0").place("x", Some("game:/other/x")).file("x", b"1"),
            PackFolder::new("ann/bc", "1.0.0").place("missing.dll", Some("game:/horizon/m.dll")),
        ] {
            p.build_hzpack(&file);
            assert!(stage(&file, &t.staging, None).is_err());
        }
    }

    #[test]
    fn rejects_duplicates_and_missing_manifest() {
        let t = TempGame::new();
        let file = t.staging.join("in/a.hzpack");
        pack().build_zip(&file, &[("BIN/A.DLL", b"x")]);
        assert!(matches!(stage(&file, &t.staging, None), Err(ApplyError::Invalid(_))));
        let mut zw = zip::ZipWriter::new(File::create(&file).unwrap());
        zw.start_file("x.txt", zip::write::SimpleFileOptions::default()).unwrap();
        zw.finish().unwrap();
        assert!(stage(&file, &t.staging, None).is_err());
        fs::write(&file, b"not a zip").unwrap();
        assert!(stage(&file, &t.staging, None).is_err());
    }
}
