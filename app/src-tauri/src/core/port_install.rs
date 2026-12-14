//! One-click install of a community port that publishes a ready-to-run `.exe` in its latest release on GitHub, Codeberg or
//! git.gtahub.st (a port launcher like any other single-file program). The `.exe` is checked against the checksum GitHub shows
//! for it, or the checksum file the release carries; a release with neither is installed only when the person says so. That
//! check finds a damaged or swapped file, not a malicious author: the person confirms they trust the port first. HorizonMods
//! never starts the program while installing; it starts only when the person launches the game.
use super::api::ApiRequest;
use super::launcher::Launcher;
use super::ports::{segment_ok, Gpu};
use super::{Backend, Res};
use crate::error::invalid;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::PathBuf;

const MAX_DOWNLOAD: u64 = 1_000_000_000;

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
    /// The installed program, now the launcher.
    pub launcher: Launcher,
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

/// Whether Install can be tried for this repository address (the release may still have no `.exe`).
pub(crate) fn installable(url: &str) -> bool {
    parse_repo(url).is_some()
}

fn releases_url(r: &Repo) -> String {
    if r.host == "github.com" {
        format!("https://api.github.com/repos/{}/{}/releases?per_page=10", r.owner, r.name)
    } else {
        format!("https://{}/api/v1/repos/{}/{}/releases?limit=10", r.host, r.owner, r.name)
    }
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

/// How well a release file fits this PC; `None` means not a candidate (not a program, an installer, or for another system or card).
fn score(a: &Asset, gpu: &Gpu) -> Option<i32> {
    let lower = a.name.to_lowercase();
    if !lower.ends_with(".exe") || ["setup", "install", "uninstall", "update", "patch", "debug", "symbol", "crash"].iter().any(|w| lower.contains(w)) {
        return None;
    }
    let tokens: Vec<&str> = lower.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    let has = |set: &[&str]| tokens.iter().any(|t| set.contains(t));
    if has(&["linux", "macos", "mac", "darwin", "arm64", "aarch64"]) {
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
    if lower.contains("launcher") {
        s += 3;
    }
    if has(&["windows", "win", "win64", "x64", "portable"]) {
        s += 2;
    }
    Some(s)
}

fn pick<'a>(assets: &'a [Asset], gpu: &Gpu) -> Option<&'a Asset> {
    // the better score wins; among equals the smaller download
    assets.iter().filter_map(|a| score(a, gpu).map(|s| (s, a))).max_by(|x, y| x.0.cmp(&y.0).then(y.1.size.cmp(&x.1.size))).map(|(_, a)| a)
}

/// Names a checksum file might have.
fn looks_like_sums(a: &Asset) -> bool {
    let l = a.name.to_lowercase();
    (l.contains("sha256") || l.contains("checksum")) && !l.ends_with(".sig") && !l.ends_with(".asc") && !l.ends_with(".minisig")
}

struct Found {
    repo: Repo,
    tag: String,
    asset: Asset,
    sum: Option<String>,
}

impl Backend {
    fn find_release(&self, url: &str) -> Res<Found> {
        let repo = parse_repo(url).ok_or_else(|| invalid("HorizonMods can install ports from GitHub, Codeberg and git.gtahub.st only. Open the repository and install it yourself."))?;
        let body = self.deps.api.call(ApiRequest::get(releases_url(&repo)))?;
        let list: Value = serde_json::from_str(&body).map_err(|_| invalid("The host sent something unexpected."))?;
        let gpu = super::ports::host_gpu();
        for rel in list.as_array().map(Vec::as_slice).unwrap_or_default().iter().filter(|r| r["draft"].as_bool() != Some(true)) {
            let assets = assets_of(rel, &repo.host);
            let Some(asset) = pick(&assets, gpu) else { continue };
            if asset.size == 0 || asset.size > MAX_DOWNLOAD {
                continue;
            }
            let tag: String = rel["tag_name"].as_str().unwrap_or("release").chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')).take(60).collect();
            let mut sum = asset.digest.clone();
            for s in assets.iter().filter(|s| looks_like_sums(s)).take(3) {
                if sum.is_some() {
                    break;
                }
                let mut text = String::new();
                if let Ok(mut r) = self.deps.http.get(&s.url, 0)
                    && r.body.by_ref().take(1_000_000).read_to_string(&mut text).is_ok()
                {
                    sum = sum_for(&text, &asset.name);
                }
            }
            return Ok(Found { repo, tag, asset: asset.clone(), sum });
        }
        Err(invalid("The latest releases of this port have no ready-to-run .exe for Windows and your graphics card. Open the repository and install it yourself."))
    }

    /// What Install would download, so the person can confirm it.
    pub fn ports_plan(&self, url: &str) -> Res<PortPlan> {
        let f = self.find_release(url)?;
        Ok(PortPlan { asset: f.asset.name, size: f.asset.size, tag: f.tag, verified: f.sum.is_some() })
    }

    /// Downloads the `.exe`, checks it, sets it as the launcher (it starts the game by itself) and follows the port's updates.
    pub fn ports_install(&self, display: &str, url: &str, allow_unverified: bool) -> Res<PortInstalled> {
        let f = self.find_release(url)?;
        if f.sum.is_none() && !allow_unverified {
            return Err(invalid("This release has no checksum, so the download cannot be checked. Confirm that you want to install it anyway."));
        }
        // the file name comes from the host: keep letters, digits and a few marks only
        let file_name: String = f.asset.name.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' }).collect();
        let base: PathBuf = self.dirs.root.join("ports").join(format!("{}__{}", f.repo.owner, f.repo.name));
        let target = base.join(&f.tag);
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
        if f.sum.as_ref().is_some_and(|w| *w != got) {
            let _ = std::fs::remove_file(&part);
            return Err(invalid("The download does not match the checksum the release lists, so it was thrown away."));
        }
        // a copy that is running right now cannot be replaced: say so, and leave it whole
        std::fs::create_dir_all(&target)?;
        let exe = target.join(&file_name);
        let _ = std::fs::remove_file(&exe);
        if std::fs::rename(&part, &exe).is_err() {
            let _ = std::fs::remove_file(&part);
            return Err(invalid("The installed port is in use. Close it and try again."));
        }
        let launcher = self.launcher_set(&exe.display().to_string(), "", true)?;
        // older installed releases of this port are no longer needed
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
    fn a_sum_is_read_for_the_named_file_only() {
        let h = "a".repeat(64);
        let k = "b".repeat(64);
        let file = format!("{h}  one.exe\n{k} *two.exe\nnot a line\n");
        assert_eq!(sum_for(&file, "one.exe").unwrap(), h);
        assert_eq!(sum_for(&file, "two.exe").unwrap(), k);
        assert!(sum_for(&file, "three.exe").is_none());
        assert!(sum_for("zz  one.exe", "one.exe").is_none());
        // a file holding a single bare hash belongs to the file it sits next to
        assert_eq!(sum_for(&format!("{h}\n"), "x.exe").unwrap(), h);
        assert!(sum_for(&format!("{h}\n{k}\n"), "x.exe").is_none());
    }

    #[test]
    fn only_repositories_on_known_hosts_can_be_installed() {
        assert!(installable("https://github.com/a/b") && installable("https://GitHub.com/a/b/releases") && installable("https://codeberg.org/a/b/"));
        assert!(installable("https://git.gtahub.st/a/b.git"));
        assert!(!installable("https://radicle.network/a/b") && !installable("http://github.com/a/b") && !installable("https://github.com/a/b c"));
    }

    #[test]
    fn the_program_is_chosen_for_this_card_and_installers_are_never_picked() {
        let all = [
            asset("port-launcher-amd.exe", 50),
            asset("port-launcher-nvidia.exe", 51),
            asset("port-launcher-arc.exe", 52),
            asset("Port-Setup.exe", 199),
            asset("port-1.2.zip", 10),
            asset("port-linux.exe", 1),
        ];
        assert_eq!(pick(&all, &gpu(true, false)).unwrap().name, "port-launcher-amd.exe");
        assert_eq!(pick(&all, &gpu(false, true)).unwrap().name, "port-launcher-nvidia.exe");
        assert!(pick(&[asset("Port-Setup.exe", 1), asset("port.zip", 1), asset("port.msi", 1)], &gpu(false, false)).is_none());
        assert_eq!(pick(&[asset("a.exe", 20), asset("b.exe", 10)], &gpu(false, false)).unwrap().name, "b.exe");
    }
}
