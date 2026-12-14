//! One-click install of a community port from its GitHub release, for ports that have a recipe in `ports.recipes.json`.
//! A recipe says which release file to take, how to check it, and what to start. Nothing is guessed: no recipe, no install.
//! The download is checked against the checksum file the same release publishes (that catches a damaged or swapped file, not
//! a malicious author: the person confirms they trust the port first). Nothing inside the archive is ever run by us.
use super::api::ApiRequest;
use super::launcher::Launcher;
use super::{Backend, Res};
use crate::error::invalid;
use hz_pack::safe_path::is_safe_rel_path;
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

static RECIPES: &str = include_str!("../../ports.recipes.json");
const MAX_DOWNLOAD: u64 = 1_000_000_000;
const MAX_UNPACKED: u64 = 6_000_000_000;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipe {
    /// The repository address as PortRadar lists it.
    pub repo: String,
    /// The release file to take; `*` matches any text.
    pub asset: String,
    /// A release file that lists SHA-256 sums (`<hex>  <name>` per line). Only needed when GitHub shows no checksum for the file.
    #[serde(default)]
    pub sums: String,
    /// The program to start, relative to the unpacked folder.
    pub exe: String,
    #[serde(default)]
    pub args: String,
}

pub(crate) fn recipes() -> Vec<Recipe> {
    serde_json::from_str(RECIPES).unwrap_or_default()
}

/// The same repository however its address is written: `…/owner/name`, with a slash, `.git`, or a page like `/releases` after it.
fn repo_key(url: &str) -> String {
    match owner_and_name(url) {
        Some((o, n)) => format!("github.com/{o}/{n}").to_lowercase(),
        None => url.trim().trim_end_matches('/').trim_end_matches(".git").to_lowercase(),
    }
}

pub(crate) fn recipe_for(url: &str) -> Option<Recipe> {
    let key = repo_key(url);
    recipes().into_iter().find(|r| repo_key(&r.repo) == key)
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

/// The sum listed for `name` in a checksum file (`hash  name` or `hash *name` per line).
pub(crate) fn sum_for(file: &str, name: &str) -> Option<String> {
    file.lines().find_map(|l| {
        let l = l.trim();
        let hex = |s: &str| (s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())).then(|| s.to_lowercase());
        if let Some((h, n)) = l.split_once(char::is_whitespace) {
            return (n.trim().trim_start_matches('*') == name).then(|| hex(h)).flatten();
        }
        None
    })
}

fn owner_and_name(repo: &str) -> Option<(String, String)> {
    let t = repo.trim();
    let rest = t.get(19..).filter(|_| t[..19].eq_ignore_ascii_case("https://github.com/"))?;
    let mut p = rest.split(['/', '?', '#']);
    let (o, n) = (p.next()?, p.next()?.trim_end_matches(".git"));
    let ok = |s: &str| !s.is_empty() && s.len() <= 100 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    (ok(o) && ok(n)).then(|| (o.to_owned(), n.to_owned()))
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
                Some((t, _)) if !t.is_empty() => { tops.insert(t.to_owned()); }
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
        let rel = match &top { Some(t) => rel.strip_prefix(t.as_str()).map(|r| r.trim_start_matches('/')).unwrap_or(rel), None => rel };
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

impl Backend {
    /// Downloads, checks, unpacks and sets the port as the launcher. Returns the launcher and the release it came from.
    pub fn ports_install(&self, display: &str, url: &str) -> Res<(Launcher, String)> {
        let recipe = recipe_for(url).ok_or_else(|| invalid("There is no install recipe for this port yet. Open its repository and install it yourself."))?;
        self.install_with(&recipe, display, url)
    }

    pub(crate) fn install_with(&self, r: &Recipe, display: &str, url: &str) -> Res<(Launcher, String)> {
        if !is_safe_rel_path(&r.exe) {
            return Err(invalid("The recipe names an unsafe program path."));
        }
        let (owner, name) = owner_and_name(&r.repo).ok_or_else(|| invalid("Only GitHub releases can be installed."))?;
        let body = self.deps.api.call(ApiRequest::get(format!("https://api.github.com/repos/{owner}/{name}/releases/latest")))?;
        let rel: Value = serde_json::from_str(&body).map_err(|_| invalid("GitHub sent something unexpected."))?;
        let tag = rel["tag_name"].as_str().unwrap_or("latest").chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')).take(60).collect::<String>();
        let find = |pat: &str| {
            rel["assets"].as_array().and_then(|a| a.iter().find(|x| x["name"].as_str().is_some_and(|n| glob_match(pat, n))))
        };
        let asset = find(&r.asset).ok_or_else(|| invalid("The latest release has no file the recipe knows. The port may have changed its release layout."))?;
        let asset_name = asset["name"].as_str().unwrap_or_default().to_owned();
        let size = asset["size"].as_u64().unwrap_or(0);
        if size == 0 || size > MAX_DOWNLOAD {
            return Err(invalid("The release file has an unexpected size."));
        }
        let link = |a: &Value| a["browser_download_url"].as_str().filter(|u| u.starts_with("https://github.com/")).map(str::to_owned);
        let asset_url = link(asset).ok_or_else(|| invalid("The release file has an unexpected address."))?;
        // GitHub computes this sum itself when the file is uploaded; the port's own checksum file is the fallback
        let github_sum = asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).filter(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit())).map(str::to_lowercase);
        let want = match github_sum {
            Some(h) => h,
            None => {
                let sums = find(&r.sums).ok_or_else(|| invalid("The release has no checksum for its file, so it will not be installed."))?;
                let sums_url = link(sums).ok_or_else(|| invalid("The checksum file has an unexpected address."))?;
                let mut text = String::new();
                self.deps.http.get(&sums_url, 0)?.body.take(1_000_000).read_to_string(&mut text)?;
                sum_for(&text, &asset_name).ok_or_else(|| invalid("The checksum file does not list the release file, so it will not be installed."))?
            }
        };

        let base: PathBuf = self.dirs.root.join("ports").join(format!("{owner}__{name}"));
        std::fs::create_dir_all(&base)?;
        let part = base.join("download.part");
        let got = (|| -> Res<String> {
            let mut resp = self.deps.http.get(&asset_url, 0)?;
            let mut f = std::fs::File::create(&part)?;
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
                f.write_all(&buf[..k])?;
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
        if got != want {
            let _ = std::fs::remove_file(&part);
            return Err(invalid("The download does not match the checksum the release lists, so it was thrown away."));
        }

        let target = base.join(&tag);
        let tmp = base.join("unpacking");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp)?;
        let unpacked = unpack(&part, &tmp);
        let _ = std::fs::remove_file(&part);
        if let Err(e) = unpacked {
            let _ = std::fs::remove_dir_all(&tmp);
            return Err(e);
        }
        if !tmp.join(&r.exe).is_file() {
            let _ = std::fs::remove_dir_all(&tmp);
            return Err(invalid(format!("The release does not contain {}. The port may have changed its release layout.", r.exe)));
        }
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
        let launcher = self.launcher_set(&target.join(&r.exe).display().to_string(), &r.args)?;
        // older unpacked releases of this port are no longer needed
        if let Ok(rd) = std::fs::read_dir(&base) {
            for e in rd.flatten().filter(|e| e.path().is_dir() && e.path() != target) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
        // an installed port is followed from now on, so the start-up check can tell when it has a newer release
        let _ = self.ports_follow(display, url);
        Ok((launcher, tag))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    }

    #[test]
    fn recipes_match_a_repository_address_loosely() {
        assert_eq!(repo_key("https://GitHub.com/A/B/"), repo_key("https://github.com/a/b.git"));
        assert_eq!(repo_key("https://github.com/Paradoxo321/rodrion-vi/releases"), repo_key("https://github.com/paradoxo321/rodrion-vi"));
        assert!(owner_and_name("https://github.com/a/b").is_some());
        assert!(owner_and_name("https://codeberg.org/a/b").is_none());
        assert!(owner_and_name("https://github.com/a/b c").is_none());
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
