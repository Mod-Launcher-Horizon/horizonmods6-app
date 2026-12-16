//! Community "ports" that let the game run on a PC, as listed by the public PortRadar site. HorizonMods only lists them and
//! opens their repository page; a port with an install recipe can also be installed (see `port_install`). Nothing is started
//! by HorizonMods itself, and no account data goes to that site.
use super::api::ApiRequest;
use super::{Backend, Res};
use crate::error::invalid;
use hz_pack::manifest::Requires;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const LIST_URL: &str = "https://portradar.net/api/builds";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Port {
    pub name: String,
    pub authors: String,
    pub url: String,
    pub nvidia: bool,
    pub amd: bool,
    pub notes: String,
    /// True when HorizonMods has a recipe to install this port in one click.
    pub installable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gpu {
    pub nvidia: bool,
    pub amd: bool,
    pub names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ports {
    pub gpu: Gpu,
    pub items: Vec<Port>,
}

fn text(v: &Value, key: &str, max: usize) -> String {
    v[key].as_str().unwrap_or_default().chars().take(max).collect()
}

/// Ports for this operating system only, with a web address we are willing to open. The list is someone else's data: every field is bounded.
pub(crate) fn parse_ports(body: &str, os: &str) -> Vec<Port> {
    let Ok(v) = serde_json::from_str::<Value>(body) else { return Vec::new() };
    v["builds"]
        .as_array()
        .map(|a| a.as_slice())
        .unwrap_or_default()
        .iter()
        .filter(|b| b["platform"] == os)
        .filter_map(|b| {
            let url = text(b, "url", 300);
            let ok = url.starts_with("https://") && !url.contains(char::is_whitespace);
            let name = text(b, "name", 60);
            (ok && !name.is_empty()).then(|| Port {
                name,
                authors: text(b, "authors", 80),
                url: url.clone(),
                nvidia: b["nvidia"] == true,
                amd: b["amd"] == true,
                notes: text(b, "notes", 200),
                installable: super::port_install::installable(&url),
            })
        })
        .collect()
}

/// Ports we list ourselves because the public list does not carry them (yet). Added only when the list lacks the same address.
pub(crate) fn with_builtin(mut items: Vec<Port>, os: &str) -> Vec<Port> {
    const URL: &str = "https://github.com/fablinoo/kelvaroq";
    if os == "windows" && !items.iter().any(|p| p.url.trim_end_matches('/').eq_ignore_ascii_case(URL)) {
        items.push(Port {
            name: "Kelvaroq".into(),
            authors: "fablinoo".into(),
            url: URL.into(),
            nvidia: true,
            amd: true,
            notes: "Runs Xbox Series games on Windows with Direct3D 12. Needs a recent card (RTX 20, RX 6000, Arc or newer). GPL-3.0.".into(),
            installable: super::port_install::installable(URL),
        });
    }
    items
}

pub(crate) fn vendors(names: &[String]) -> Gpu {
    let has = |needles: &[&str]| names.iter().any(|n| needles.iter().any(|k| n.to_lowercase().contains(k)));
    Gpu { nvidia: has(&["nvidia", "geforce"]), amd: has(&["amd", "radeon"]), names: names.to_vec() }
}

/// Video adapters as Windows names them. shortcut: asks PowerShell once; use DXGI if this ever proves slow.
#[cfg(windows)]
fn gpu_names() -> Vec<String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", "(Get-CimInstance Win32_VideoController).Name"])
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().to_owned()).filter(|l| !l.is_empty()).collect()).unwrap_or_default()
}

/// Linux: the kernel lists each card's PCI vendor under /sys/class/drm, no tool needed. shortcut: vendor only, no model name.
#[cfg(target_os = "linux")]
fn gpu_names() -> Vec<String> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir("/sys/class/drm").into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("card") || name.contains('-') {
            continue; // card0-HDMI-A-1 and the like are connectors, not cards
        }
        let vendor = std::fs::read_to_string(entry.path().join("device/vendor")).unwrap_or_default();
        let label = match vendor.trim() {
            "0x10de" => "NVIDIA GPU",
            "0x1002" => "AMD Radeon GPU",
            "0x8086" => "Intel GPU",
            _ => continue,
        };
        if !names.iter().any(|n| n == label) {
            names.push(label.to_owned());
        }
    }
    names
}

#[cfg(not(any(windows, target_os = "linux")))]
fn gpu_names() -> Vec<String> {
    Vec::new()
}

/// This computer's video adapters, asked once (PowerShell is slow).
pub(crate) fn host_gpu() -> &'static Gpu {
    static GPU: std::sync::OnceLock<Gpu> = std::sync::OnceLock::new();
    GPU.get_or_init(|| vendors(&gpu_names()))
}

pub(crate) fn host_os() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

/// A short sentence when this computer is not what the pack was made for; None when it fits or we cannot tell.
pub(crate) fn host_note(req: &Requires, gpu: &Gpu, os: &str) -> Option<String> {
    let mut notes = Vec::new();
    let label = |g: &str| if g == "nvidia" { "NVIDIA" } else { "AMD" };
    if !req.gpu.is_empty() && (gpu.nvidia || gpu.amd) {
        let fits = req.gpu.iter().any(|g| (g == "nvidia" && gpu.nvidia) || (g == "amd" && gpu.amd));
        if !fits {
            let has = if gpu.nvidia && gpu.amd { "NVIDIA and AMD" } else if gpu.nvidia { "NVIDIA" } else { "AMD" };
            notes.push(format!("made for {} graphics cards, this PC has {has}", req.gpu.iter().map(|g| label(g)).collect::<Vec<_>>().join(" or ")));
        }
    }
    if !req.os.is_empty() && !req.os.iter().any(|o| o == os) {
        notes.push(format!("made for {}, this PC runs {os}", req.os.join(" or ")));
    }
    (!notes.is_empty()).then(|| notes.join("; "))
}

const FOLLOW_KEY: &str = "ports.followed";

/// A port the person downloaded and wants to hear about. `seen` is the newest commit of its repository when they followed it
/// or last said they had updated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Followed {
    pub name: String,
    pub url: String,
    pub seen: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PortUpdate {
    pub name: String,
    pub url: String,
    pub installable: bool,
}

pub(crate) fn segment_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 100 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// The address that answers "what is the newest commit" for a repository on a host we know how to ask. Other hosts: None.
/// shortcut: GitHub and Forgejo-style hosts only; add Radicle when it has a plain web API.
pub(crate) fn newest_commit_url(repo: &str) -> Option<String> {
    let rest = repo.strip_prefix("https://")?;
    let (host, path) = rest.split_once('/')?;
    let mut parts = path.split(['/', '?', '#']);
    let owner = parts.next().filter(|p| segment_ok(p))?;
    let name = parts.next().map(|n| n.strip_suffix(".git").unwrap_or(n)).filter(|p| segment_ok(p))?;
    match host {
        "github.com" => Some(format!("https://api.github.com/repos/{owner}/{name}/commits?per_page=1")),
        "codeberg.org" | "git.gtahub.st" => Some(format!("https://{host}/api/v1/repos/{owner}/{name}/commits?limit=1&stat=false&verification=false&files=false")),
        _ => None,
    }
}

impl Backend {
    fn newest_commit(&self, repo: &str) -> Res<String> {
        let api = newest_commit_url(repo).ok_or_else(|| invalid("HorizonMods cannot check this host for updates. Open the repository yourself now and then."))?;
        let body = self.deps.api.call(ApiRequest::get(api))?;
        let v: Value = serde_json::from_str(&body).map_err(|_| invalid("The repository host sent something unexpected."))?;
        v[0]["sha"].as_str().filter(|s| !s.is_empty() && s.len() <= 64).map(str::to_owned).ok_or_else(|| invalid("That repository has no commits to follow."))
    }

    pub fn ports_followed(&self) -> Vec<Followed> {
        self.kv_json(FOLLOW_KEY).unwrap_or_default()
    }

    /// Remembers the repository's newest commit as what the person has now.
    pub fn ports_follow(&self, name: &str, url: &str) -> Res<Vec<Followed>> {
        let seen = self.newest_commit(url)?;
        let mut all = self.ports_followed();
        all.retain(|f| f.url != url);
        all.push(Followed { name: name.chars().take(60).collect(), url: url.to_owned(), seen });
        self.set_kv_json(FOLLOW_KEY, &all)?;
        Ok(all)
    }

    pub fn ports_unfollow(&self, url: &str) -> Res<Vec<Followed>> {
        let mut all = self.ports_followed();
        all.retain(|f| f.url != url);
        self.set_kv_json(FOLLOW_KEY, &all)?;
        Ok(all)
    }

    /// The person says they have updated: the newest commit becomes what they have.
    pub fn ports_mark_updated(&self, url: &str) -> Res<Vec<Followed>> {
        let seen = self.newest_commit(url)?;
        let mut all = self.ports_followed();
        for f in all.iter_mut().filter(|f| f.url == url) {
            f.seen.clone_from(&seen);
        }
        self.set_kv_json(FOLLOW_KEY, &all)?;
        Ok(all)
    }

    /// Followed ports whose repository has a newer commit. A host that cannot be reached is skipped, not reported.
    pub fn ports_check(&self) -> Vec<PortUpdate> {
        self.ports_followed()
            .into_iter()
            .filter(|f| self.newest_commit(&f.url).is_ok_and(|now| now != f.seen))
            .map(|f| PortUpdate { installable: super::port_install::installable(&f.url), name: f.name, url: f.url })
            .collect()
    }

    pub fn ports_list(&self) -> Res<Ports> {
        let body = self.deps.api.call(ApiRequest::get(LIST_URL.to_owned()))?;
        Ok(Ports { gpu: host_gpu().clone(), items: with_builtin(parse_ports(&body, host_os()), host_os()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kelvaroq_is_listed_once_on_windows_and_can_be_installed() {
        let list = with_builtin(parse_ports("{\"builds\":[]}", "windows"), "windows");
        assert_eq!(list.len(), 1);
        assert!(list[0].name == "Kelvaroq" && list[0].installable);
        assert_eq!(with_builtin(list, "windows").len(), 1, "never twice");
        assert!(with_builtin(Vec::new(), "linux").is_empty());
    }

    #[test]
    fn only_windows_ports_with_a_safe_address_are_listed_and_fields_are_bounded() {
        let body = r#"{"builds":[
          {"platform":"windows","name":"a","authors":"x","url":"https://github.com/x/a","nvidia":true,"amd":false,"notes":""},
          {"platform":"macos","name":"m","authors":"x","url":"https://github.com/x/m","nvidia":false,"amd":false},
          {"platform":"windows","name":"b","authors":"y","url":"javascript:alert(1)","nvidia":true,"amd":true},
          {"platform":"windows","name":"c","authors":"y","url":"http://example.com/c","nvidia":true,"amd":true},
          {"platform":"windows","name":"","authors":"y","url":"https://github.com/y/c","nvidia":true,"amd":true},
          {"platform":"windows","name":"d","authors":"z","url":"https://git.example/z/d","amd":true,"notes":"fine"}]}"#;
        let p = parse_ports(body, "windows");
        assert_eq!(parse_ports(body, "macos").iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["m"]);
        assert_eq!(p.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["a", "d"]);
        assert!(p[0].nvidia && !p[0].amd && !p[1].nvidia && p[1].amd);
        assert!(parse_ports("not json", "windows").is_empty());
        let long = format!(r#"{{"builds":[{{"platform":"windows","name":"{}","url":"https://a.b/c"}}]}}"#, "n".repeat(500));
        assert_eq!(parse_ports(&long, "windows")[0].name.len(), 60);
    }

    #[test]
    fn a_pack_made_for_another_card_or_system_gets_a_note_and_a_fitting_one_does_not() {
        let amd = vendors(&["AMD Radeon RX 9060 XT".to_owned()]);
        let nv = Requires { gpu: vec!["nvidia".into()], os: vec![] };
        assert_eq!(host_note(&nv, &amd, "windows").unwrap(), "made for NVIDIA graphics cards, this PC has AMD");
        let both = Requires { gpu: vec!["nvidia".into(), "amd".into()], os: vec!["windows".into()] };
        assert!(host_note(&both, &amd, "windows").is_none());
        assert_eq!(host_note(&both, &amd, "linux").unwrap(), "made for windows, this PC runs linux");
        // unknown card: no guess
        assert!(host_note(&nv, &vendors(&[]), "windows").is_none());
        assert!(host_note(&Requires::default(), &amd, "linux").is_none());
    }

    #[test]
    fn only_known_hosts_and_clean_repository_names_are_asked() {
        assert_eq!(newest_commit_url("https://github.com/a/b").unwrap(), "https://api.github.com/repos/a/b/commits?per_page=1");
        assert!(newest_commit_url("https://github.com/a/b.git/releases").unwrap().contains("/repos/a/b/"));
        assert!(newest_commit_url("https://codeberg.org/a/b").unwrap().starts_with("https://codeberg.org/api/v1/repos/a/b/"));
        assert!(newest_commit_url("https://evil.example/a/b").is_none());
        assert!(newest_commit_url("http://github.com/a/b").is_none());
        assert!(newest_commit_url("https://github.com/a").is_none());
        assert!(newest_commit_url("https://github.com/a/b c").is_none());
        assert!(newest_commit_url("https://radicle.network/nodes/x").is_none());
    }

    #[test]
    fn gpu_vendors_come_from_the_adapter_names() {
        let g = vendors(&["AMD Radeon RX 9060 XT".to_owned(), "Microsoft Basic Display Adapter".to_owned()]);
        assert!(g.amd && !g.nvidia);
        let g = vendors(&["NVIDIA GeForce RTX 4070".to_owned()]);
        assert!(g.nvidia && !g.amd);
        let g = vendors(&[]);
        assert!(!g.nvidia && !g.amd);
    }
}
