//! One-click install of a community port from a release on GitHub, Codeberg or git.gtahub.st.
//! The release file is chosen by rules (a zip for Windows, made for this PC's graphics card, not a source or update-only file),
//! unless `ports.recipes.json` names it for that port. The download is checked against the checksum GitHub shows for the file,
//! or the checksum file the release carries. A release with neither is installed only when the person says so. That check finds a
//! damaged or swapped file, not a malicious author: the person confirms they trust the port first. Nothing in the archive is
//! ever started by HorizonMods during the install; the port starts only when the person launches the game.
use super::api::ApiRequest;
use super::launcher::Launcher;
use super::ports::{segment_ok, Gpu};
use super::{Backend, Res};
use crate::error::invalid;
use hz_pack::safe_path::is_safe_rel_path;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

static RECIPES: &str = include_str!("../../ports.recipes.json");
const MAX_DOWNLOAD: u64 = 1_000_000_000;
const MAX_UNPACKED: u64 = 6_000_000_000;

/// Optional per-port override of the rules below.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    /// The repository address as PortRadar lists it.
    pub repo: String,
    /// The release file to take; `*` matches any text.
    pub asset: String,
    /// A release file that lists SHA-256 sums. Only needed when GitHub shows no checksum for the file and the name is unusual.
    #[serde(default)]
    pub sums: String,
    /// The program to start, relative to the unpacked folder.
    pub exe: String,
    #[serde(default)]
    pub args: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PortPlan {
    pub asset: String,
    pub size: u64,
    pub tag: String,
    /// A checksum for the file is known, so the download will be checked.
    pub verified: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortInstalled {
    pub folder: String,
    pub tag: String,
    /// Set when the program that starts the port was found and made the launcher.
    pub launcher: Option<Launcher>,
}

pub(crate) fn recipes() -> Vec<Recipe> {
    serde_json::from_str(RECIPES).unwrap_or_default()
}

#[derive(Debug, Clone)]
struct Repo {
    host: String,
    owner: String,
    name: String,
}

/// shortcut: GitHub and Forgejo-style hosts only; add others when they have a plain releases API.
fn parse_repo(url: &str) -> Option<Repo> {
    let t = url.trim();
    let rest = t.get(8..).filter(|_| t[..8].eq_ignore_ascii_case("https://"))?;
    let (host, path) = rest.split_once('/')?;
    let host = host.to_lowercase();
    if !matches!(host.as_str(), "github.com" | "codeberg.org" | "git.gtahub.st") {
        return None;
    }
    let mut p = path.split(['/', '?', '#']);
    let owner = p.next().filter(|s| segment_ok(s))?;
    let name = p.next().map(|n| n.strip_suffix(".git").unwrap_or(n)).filter(|s| segment_ok(s))?;
    Some(Repo { host, owner: owner.to_owned(), name: name.to_owned() })
}

/// Whether Install can be offered for this repository address.
pub(crate) fn installable(url: &str) -> bool {
    parse_repo(url).is_some()
}

/// The same repository however its address is written: with a slash, `.git`, or a page like `/releases` after it.
fn repo_key(url: &str) -> String {
    match parse_repo(url) {
        Some(r) => format!("{}/{}/{}", r.host, r.owner, r.name).to_lowercase(),
        None => url.trim().trim_end_matches('/').trim_end_matches(".git").to_lowercase(),
    }
}

fn recipe_for(url: &str) -> Option<Recipe> {
    let key = repo_key(url);
    recipes().into_iter().find(|r| repo_key(&r.repo) == key)
}

fn releases_url(r: &Repo) -> String {
    if r.host == "github.com" {
        format!("https://api.github.com/repos/{}/{}/releases?per_page=10", r.owner, r.name)
    } else {
        format!("https://{}/api/v1/repos/{}/{}/releases?limit=10", r.host, r.owner, r.name)
    }
}

pub(crate) fn glob_match(pattern: &str, name: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if parts.len() == 1 {
        return pattern == name;
    }
    if !name.starts_with(first) || !name.ends_with(last) || name.len() < first.len() + last.len() {
        return false;
    }
    let mut rest = &name[first.len()..name.len() - last.len()];
    for mid in &parts[1..parts.len() - 1] {
        match rest.find(mid) {
            Some(i) => rest = &rest[i + mid.len()..],
            None => return false,
        }
    }
    true
}

fn hex64(s: &str) -> Option<String> {
    (s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())).then(|| s.to_lowercase())
}

/// The sum listed for `name` in a checksum file (`hash  name` or `hash *name` per line); a file holding one bare hash is for its sibling.
pub(crate) fn sum_for(file: &str, name: &str) -> Option<String> {
    let listed = file.lines().find_map(|l| {
        let (h, n) = l.trim().split_once(char::is_whitespace)?;
        (n.trim().trim_start_matches('*') == name).then(|| hex64(h)).flatten()
    });
    listed.or_else(|| {
        let mut words = file.split_whitespace();
        let one = words.next().and_then(hex64);
        words.next().is_none().then_some(one).flatten()
    })
}

#[derive(Debug, Clone)]
struct Asset {
    name: String,
    size: u64,
    url: String,
    digest: Option<String>,
}

fn assets_of(release: &Value, host: &str) -> Vec<Asset> {
    release["assets"].as_array().map_or_else(Vec::new, |a| {
        a.iter()
            .filter_map(|x| {
                let url = x["browser_download_url"].as_str().filter(|u| u.starts_with(&format!("https://{host}/")))?.to_owned();
                let digest = x["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).and_then(hex64);
                Some(Asset { name: x["name"].as_str()?.to_owned(), size: x["size"].as_u64().unwrap_or(0), url, digest })
            })
            .collect()
    })
}

/// How well a release file fits this PC; `None` means not a candidate.
fn score(a: &Asset, gpu: &Gpu) -> Option<i32> {
    let lower = a.name.to_lowercase();
    if !lower.ends_with(".zip") || ["source", "src", "symbol", "debug", "update", "patch", "delta", "hotfix"].iter().any(|w| lower.contains(w)) {
        return None;
    }
    let tokens: Vec<&str> = lower.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    let has = |set: &[&str]| tokens.iter().any(|t| set.contains(t));
    if has(&["linux", "macos", "mac", "darwin", "proton", "arm64", "aarch64", "android", "wsl"]) {
        return None;
    }
    let (amd, nv, arc) = (has(&["amd", "radeon", "rdna"]), has(&["nvidia", "geforce"]), has(&["arc"]));
    if gpu.amd && !gpu.nvidia && (nv || arc) || gpu.nvidia && !gpu.amd && (amd || arc) {
        return None;
    }
    let mut s = 0;
    if (gpu.amd && amd) || (gpu.nvidia && nv) {
        s += 10;
    }
    if has(&["full"]) {
        s += 5;
    }
    if has(&["universal"]) {
        s += 4;
    }
    if has(&["windows", "win", "win64", "x64", "portable"]) {
        s += 3;
    }
    Some(s)
}

fn pick<'a>(assets: &'a [Asset], gpu: &Gpu, recipe: Option<&Recipe>) -> Option<&'a Asset> {
    if let Some(r) = recipe {
        return assets.iter().find(|a| glob_match(&r.asset, &a.name));
    }
    // the better score wins; among equals the smaller download
    assets.iter().filter_map(|a| score(a, gpu).map(|s| (s, a))).max_by(|x, y| x.0.cmp(&y.0).then(y.1.size.cmp(&x.1.size))).map(|(_, a)| a)
}

/// Names a checksum file might have.
fn looks_like_sums(a: &Asset) -> bool {
    let l = a.name.to_lowercase();
    (l.contains("sha256") || l.contains("checksum")) && !l.ends_with(".sig") && !l.ends_with(".asc") && !l.ends_with(".minisig")
}

/// Unpacks a zip into `dest`, refusing any path that could leave it and any link.
fn unpack(zip_path: &Path, dest: &Path) -> Res<()> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(zip_path)?).map_err(|_| invalid("The downloaded file is not a zip archive."))?;
    // an archive that is one folder holding everything is unpacked without that folder, so the recipe does not need the version in its path
    let top = {
        let mut tops = std::collections::BTreeSet::new();
        let mut loose = false;
        for i in 0..zip.len() {
            let n = zip.name_for_index(i).and_then(|r| r.ok()).unwrap_or_default().replace('\\', "/");
            match n.split_once('/') {
                Some((t, _)) if !t.is_empty() => {
                    tops.insert(t.to_owned());
                }
                _ => loose = true,
            }
        }
        let one = tops.len() == 1;
        tops.into_iter().next().filter(|t| one && !loose && t != "." && !t.contains(':') && is_safe_rel_path(t))
    };
    let mut total = 0u64;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|_| invalid("The archive is damaged."))?;
        let name = f.name().map_err(|_| invalid("The archive has an unreadable file name."))?.replace('\\', "/");
        if f.unix_mode().is_some_and(|m| m & 0o170_000 == 0o120_000) {
            return Err(invalid("The archive contains a link, which is not allowed."));
        }
        let rel = name.trim_end_matches('/');
        let rel = match &top {
            Some(t) => rel.strip_prefix(t.as_str()).map(|r| r.trim_start_matches('/')).unwrap_or(rel),
            None => rel,
        };
        if rel.is_empty() && top.is_some() {
            continue;
        }
        // ':' would name an NTFS alternate data stream, '.' a no-op folder; neither belongs in a program archive
        if rel.is_empty() || !is_safe_rel_path(rel) || rel.contains(':') || rel.split('/').any(|seg| seg == ".") {
            return Err(invalid(format!("The archive has an unsafe path: {name}")));
        }
        let out = dest.join(rel);
        if f.is_dir() || name.ends_with('/') {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut w = std::fs::File::create(&out)?;
        // counted as written, not as the header claims: a lying header cannot fill the disk
        total += std::io::copy(&mut (&mut f).take(MAX_UNPACKED + 1 - total), &mut w)?;
        if total > MAX_UNPACKED {
            return Err(invalid("The archive is larger than the allowed size."));
        }
    }
    Ok(())
}

/// The program that starts a port, when it can be told: a `.exe` named like a launcher, or one the port keeps at its top.
/// Engine programs deeper inside (they need arguments) and installers are never picked.
fn find_start_exe(root: &Path) -> Option<String> {
    fn walk(dir: &Path, rel: &str, depth: u32, out: &mut Vec<(String, u32)>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let path = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            match e.file_type() {
                Ok(t) if t.is_dir() && depth < 1 => walk(&e.path(), &path, depth + 1, out),
                Ok(t) if t.is_file() && name.to_lowercase().ends_with(".exe") => out.push((path, depth)),
                _ => {}
            }
        }
    }
    let mut all = Vec::new();
    walk(root, "", 0, &mut all);
    let skip = ["unins", "setup", "install", "update", "crash", "redist", "benchmark", "clear", "dxwebsetup", "vc_"];
    all.into_iter()
        .filter(|(p, _)| {
            let n = p.rsplit('/').next().unwrap_or(p).to_lowercase();
            !skip.iter().any(|w| n.contains(w))
        })
        .filter_map(|(p, d)| {
            let n = p.rsplit('/').next().unwrap_or(&p).to_lowercase();
            let rank = if n.contains("launcher") {
                0
            } else if ["play", "start", "run"].iter().any(|w| n.starts_with(w)) {
                1
            } else if d == 0 {
                2
            } else {
                return None;
            };
            Some((rank, d, p))
        })
        .min()
        .map(|(_, _, p)| p)
}

struct Found {
    repo: Repo,
    tag: String,
    asset: Asset,
    sum: Option<String>,
    recipe: Option<Recipe>,
}

impl Backend {
    fn find_release(&self, url: &str) -> Res<Found> {
        let repo = parse_repo(url).ok_or_else(|| invalid("HorizonMods can install ports from GitHub, Codeberg and git.gtahub.st only. Open the repository and install it yourself."))?;
        let recipe = recipe_for(url);
        let body = self.deps.api.call(ApiRequest::get(releases_url(&repo)))?;
        let list: Value = serde_json::from_str(&body).map_err(|_| invalid("The host sent something unexpected."))?;
        let gpu = super::ports::host_gpu();
        for rel in list.as_array().map(Vec::as_slice).unwrap_or_default().iter().filter(|r| r["draft"].as_bool() != Some(true)) {
            let assets = assets_of(rel, &repo.host);
            let Some(asset) = pick(&assets, gpu, recipe.as_ref()) else { continue };
            if asset.size == 0 || asset.size > MAX_DOWNLOAD {
                continue;
            }
            let tag: String = rel["tag_name"].as_str().unwrap_or("release").chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')).take(60).collect();
            let mut sum = asset.digest.clone();
            if sum.is_none() {
                let wanted = recipe.as_ref().map(|r| r.sums.as_str()).filter(|s| !s.is_empty());
                for s in assets.iter().filter(|s| wanted.map_or_else(|| looks_like_sums(s), |w| glob_match(w, &s.name))).take(3) {
                    let mut text = String::new();
                    if let Ok(mut r) = self.deps.http.get(&s.url, 0)
                        && r.body.by_ref().take(1_000_000).read_to_string(&mut text).is_ok()
                    {
                        sum = sum_for(&text, &asset.name);
                    }
                    if sum.is_some() {
                        break;
                    }
                }
            }
            return Ok(Found { repo, tag, asset: asset.clone(), sum, recipe });
        }
        Err(invalid("No release of this port has a zip file made for Windows and your graphics card. Open the repository and install it yourself."))
    }

    /// What Install would download, so the person can confirm it.
    pub fn ports_plan(&self, url: &str) -> Res<PortPlan> {
        let f = self.find_release(url)?;
        Ok(PortPlan { asset: f.asset.name, size: f.asset.size, tag: f.tag, verified: f.sum.is_some() })
    }

    /// Downloads, checks, unpacks, sets the port as the launcher when its start program is clear, and follows its updates.
    pub fn ports_install(&self, display: &str, url: &str, allow_unverified: bool) -> Res<PortInstalled> {
        let f = self.find_release(url)?;
        if f.sum.is_none() && !allow_unverified {
            return Err(invalid("This release has no checksum, so the download cannot be checked. Confirm that you want to install it anyway."));
        }
        let want = f.sum.clone();
        let base: PathBuf = self.dirs.root.join("ports").join(format!("{}__{}", f.repo.owner, f.repo.name));
        std::fs::create_dir_all(&base)?;
        let part = base.join("download.part");
        let got = (|| -> Res<String> {
            let mut resp = self.deps.http.get(&f.asset.url, 0)?;
            let mut file = std::fs::File::create(&part)?;
            let (mut h, mut buf, mut n) = (Sha256::new(), vec![0u8; 256 * 1024], 0u64);
            loop {
                let k = resp.body.read(&mut buf)?;
                if k == 0 {
                    break;
                }
                n += k as u64;
                if n > MAX_DOWNLOAD {
                    return Err(invalid("The download is larger than the allowed size."));
                }
                h.update(&buf[..k]);
                file.write_all(&buf[..k])?;
            }
            Ok(hex::encode(h.finalize()))
        })();
        let got = match got {
            Ok(g) => g,
            Err(e) => {
                let _ = std::fs::remove_file(&part);
                return Err(e);
            }
        };
        if want.as_ref().is_some_and(|w| *w != got) {
            let _ = std::fs::remove_file(&part);
            return Err(invalid("The download does not match the checksum the release lists, so it was thrown away."));
        }

        let target = base.join(&f.tag);
        let tmp = base.join("unpacking");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp)?;
        let unpacked = unpack(&part, &tmp);
        let _ = std::fs::remove_file(&part);
        if let Err(e) = unpacked {
            let _ = std::fs::remove_dir_all(&tmp);
            return Err(e);
        }
        let exe = match &f.recipe {
            Some(r) if !is_safe_rel_path(&r.exe) => {
                let _ = std::fs::remove_dir_all(&tmp);
                return Err(invalid("The recipe names an unsafe program path."));
            }
            Some(r) if !tmp.join(&r.exe).is_file() => {
                let _ = std::fs::remove_dir_all(&tmp);
                return Err(invalid(format!("The release does not contain {}. The port may have changed its release layout.", r.exe)));
            }
            Some(r) => Some(r.exe.clone()),
            None => find_start_exe(&tmp),
        };
        // a port that is running from this folder cannot be replaced: say so, and leave the old install whole
        if target.exists() {
            let old = base.join("replaced");
            let _ = std::fs::remove_dir_all(&old);
            if std::fs::rename(&target, &old).is_err() {
                let _ = std::fs::remove_dir_all(&tmp);
                return Err(invalid("The installed port is in use. Close it and try again."));
            }
            let _ = std::fs::remove_dir_all(&old);
        }
        std::fs::rename(&tmp, &target)?;
        let launcher = match exe {
            Some(e) => Some(self.launcher_set(&target.join(&e).display().to_string(), f.recipe.as_ref().map_or("", |r| r.args.as_str()), true)?),
            None => None,
        };
        // older unpacked releases of this port are no longer needed
        if let Ok(rd) = std::fs::read_dir(&base) {
            for e in rd.flatten().filter(|e| e.path().is_dir() && e.path() != target) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
        // an installed port is followed from now on, so the start-up check can tell when it has a newer release
        let _ = self.ports_follow(display, url);
        Ok(PortInstalled { folder: target.display().to_string(), tag: f.tag, launcher })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(name: &str, size: u64) -> Asset {
        Asset { name: name.into(), size, url: format!("https://github.com/a/b/releases/download/v1/{name}"), digest: None }
    }
    fn gpu(amd: bool, nvidia: bool) -> Gpu {
        Gpu { amd, nvidia, names: vec![] }
    }

    #[test]
    fn patterns_match_with_wildcards() {
        assert!(glob_match("Vespera-windows-x64.zip", "Vespera-windows-x64.zip"));
        assert!(glob_match("dilih-stable-*.zip", "dilih-stable-1.4.1.zip"));
        assert!(glob_match("*-windows-*.zip", "yotikz-v2.7-windows-x64.zip"));
        assert!(!glob_match("dilih-stable-*.zip", "dilih-stable-1.4.1.zip.sha"));
        assert!(!glob_match("a*b", "a"));
        assert!(!glob_match("exact.zip", "other.zip"));
    }

    #[test]
    fn a_sum_is_read_for_the_named_file_only() {
        let h = "a".repeat(64);
        let k = "b".repeat(64);
        let file = format!("{h}  one.zip\n{k} *two.zip\nnot a line\n");
        assert_eq!(sum_for(&file, "one.zip").unwrap(), h);
        assert_eq!(sum_for(&file, "two.zip").unwrap(), k);
        assert!(sum_for(&file, "three.zip").is_none());
        assert!(sum_for("zz  one.zip", "one.zip").is_none());
        // a file holding a single bare hash belongs to the file it sits next to
        assert_eq!(sum_for(&format!("{h}\n"), "x.zip").unwrap(), h);
        assert!(sum_for(&format!("{h}\n{k}\n"), "x.zip").is_none());
    }

    #[test]
    fn addresses_of_one_repository_match_and_other_hosts_are_refused() {
        assert_eq!(repo_key("https://GitHub.com/A/B/"), repo_key("https://github.com/a/b.git"));
        assert_eq!(repo_key("https://github.com/Paradoxo321/rodrion-vi/releases"), repo_key("https://github.com/paradoxo321/rodrion-vi"));
        assert!(installable("https://codeberg.org/a/b") && installable("https://git.gtahub.st/a/b") && installable("https://github.com/a/b"));
        assert!(!installable("https://radicle.network/a/b") && !installable("http://github.com/a/b") && !installable("https://github.com/a/b c"));
    }

    #[test]
    fn the_release_file_is_chosen_for_this_card_and_system() {
        let all = [
            asset("larp-v1.3.1-amd-windows-amd-FULL.zip", 134),
            asset("larp-v1.3.1-amd-windows-amd-UPDATE.zip", 19),
            asset("larp-v1.3.1-arc-windows-arc-FULL.zip", 136),
            asset("larp-v1.3.1-linux-linux-FULL.zip", 140),
            asset("larp-v1.3.1-windows-nvidia-FULL.zip", 150),
            asset("larp-v1.3.1-source.zip", 10),
            asset("Kestrel-Setup.exe", 199),
        ];
        assert_eq!(pick(&all, &gpu(true, false), None).unwrap().name, "larp-v1.3.1-amd-windows-amd-FULL.zip");
        assert_eq!(pick(&all, &gpu(false, true), None).unwrap().name, "larp-v1.3.1-windows-nvidia-FULL.zip");
        // an unknown card only drops what is clearly for another system or not a full package
        assert!(pick(&[asset("x-linux.zip", 1), asset("x-src.zip", 1), asset("Setup.exe", 1)], &gpu(false, false), None).is_none());
        assert_eq!(pick(&[asset("Dagorhir-Universal.zip", 34), asset("Dagorhir-Zen5.zip", 35)], &gpu(true, false), None).unwrap().name, "Dagorhir-Universal.zip");
    }

    #[test]
    fn the_start_program_is_found_only_when_it_is_clear() {
        let dir = tempfile::tempdir().unwrap();
        let put = |p: &str| {
            let f = dir.path().join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, b"x").unwrap();
        };
        put("bin/larp.exe");
        put("unins000.exe");
        put("series-x.cmd");
        assert_eq!(find_start_exe(dir.path()), None);
        put("Thing-Launcher.exe");
        assert_eq!(find_start_exe(dir.path()).unwrap(), "Thing-Launcher.exe");
        let other = tempfile::tempdir().unwrap();
        std::fs::write(other.path().join("port.exe"), b"x").unwrap();
        assert_eq!(find_start_exe(other.path()).unwrap(), "port.exe");
    }

    #[test]
    fn alternate_streams_and_dot_folders_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.exe:evil", "./x.txt", "bin/./y.txt"] {
            let zip_path = dir.path().join("z.zip");
            let mut w = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
            w.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(b"x").unwrap();
            w.finish().unwrap();
            let out = dir.path().join("o");
            std::fs::create_dir_all(&out).unwrap();
            assert!(unpack(&zip_path, &out).is_err(), "{name}");
        }
    }

    #[test]
    fn an_archive_cannot_write_outside_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("bad.zip");
        let mut w = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
        let opt = zip::write::SimpleFileOptions::default();
        w.start_file("../evil.txt", opt).unwrap();
        w.write_all(b"x").unwrap();
        w.finish().unwrap();
        let out = dir.path().join("out");
        std::fs::create_dir_all(&out).unwrap();
        assert!(unpack(&zip_path, &out).is_err());
        assert!(!dir.path().join("evil.txt").exists());
    }
}
