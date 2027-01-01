//! Community "ports" that let the game run on a PC, chosen by hand (see `curated`). HorizonMods only lists them and
//! opens their repository page; a port with an install recipe can also be installed (see `port_install`). Nothing is started
//! by HorizonMods itself, and no account data goes to that site.
use super::api::{ApiRequest, STATUS, UNREACHABLE};
use super::{Backend, Res};
use crate::error::{invalid, not_found, offline};
use hz_pack::manifest::Requires;
use serde::{Deserialize, Serialize};
use serde_json::Value;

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
    /// A package people hand around as a folder (no release to download): the person points HorizonMods at their copy.
    pub local: bool,
    /// Backed by HorizonMods: chosen by us, and the only ports a mod can be made for. Every other port is the player's own choice.
    pub supported: bool,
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
    /// Names of the supported ports on every system, for the Workshop (a creator on Windows can make a mod for the Linux port).
    pub supported_names: Vec<String>,
}

/// The ports HorizonMods offers: a short list chosen by hand, not a feed. Windows only; other systems get none.
pub(crate) fn curated(os: &str) -> Vec<Port> {
    if os == "linux" {
        return vec![Port { name: "PengVIn".into(), authors: "PengVIn team".into(), url: "https://radicle.network/nodes/iris.radicle.network/rad%3Az2K8fticzSEZb5PF9YDFk2GHY3V3b".into(), nvidia: false, amd: true, notes: "Linux only, AMD RDNA 2, 3 or 4. Early alpha. Built from source: needs Radicle (rad auth and rad node start), git, Rustup, a C compiler and glslang.".into(), installable: true, local: false, supported: true }];
    }
    if os != "windows" {
        return Vec::new();
    }
    let port = |name: &str, authors: &str, url: &str, nvidia: bool, amd: bool, notes: &str, local: bool| Port {
        name: name.into(),
        authors: authors.into(),
        url: url.into(),
        nvidia,
        amd,
        notes: notes.into(),
        installable: super::port_install::installable(url),
        local,
        supported: true,
    };
    vec![
        port("larp", "cnf", "https://fluxer.com/channels/1574511353316511744/1578858650338861061", true, false, "Runs the Xbox Series files of the game. Needs an NVIDIA card. Get the package from the Fluxer channel, unpack it, then choose its folder here.", true),
    ]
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

/// The short lower-case name a pack uses for a port: `PengVIn` is `pengvin`.
fn slug(name: &str) -> String {
    name.to_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-")
}

/// A short sentence when this computer is not what the pack was made for; None when it fits or we cannot tell.
/// `port` is the short name of the game port in use (None when none is set or it is not a listed one: no guess, like an unknown card).
pub(crate) fn host_note(req: &Requires, gpu: &Gpu, os: &str, port: Option<&str>) -> Option<String> {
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
    if let Some(p) = port.filter(|p| !req.ports.is_empty() && !req.ports.iter().any(|r| r == p)) {
        // the port's own spelling when it is one of ours (pengvin -> PengVIn), else just a capital
        let known: Vec<String> = ["windows", "linux"].iter().flat_map(|os| curated(os)).map(|p| p.name).collect();
        let name = |s: &str| known.iter().find(|k| slug(k) == s).cloned().unwrap_or_else(|| s.chars().next().map(|c| c.to_uppercase().chain(s.chars().skip(1)).collect::<String>()).unwrap_or_default());
        notes.push(format!("made for {}, your game port is {}", req.ports.iter().map(|r| name(r)).collect::<Vec<_>>().join(" or "), name(p)));
    }
    (!notes.is_empty()).then(|| notes.join("; "))
}

const FOLLOW_KEY: &str = "ports.followed";

/// A port the person downloaded and wants to hear about. `seen` is what its repository showed when they followed it or last said they
/// had updated: `tag:<name>` of the latest release when it has one, otherwise the newest commit (also what older follows hold).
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
        "codeberg.org" => Some(format!("https://{host}/api/v1/repos/{owner}/{name}/commits?limit=1&stat=false&verification=false&files=false")),
        _ => None,
    }
}

/// The address of the latest release, on the hosts that have one. A repository without releases answers 404.
pub(crate) fn latest_release_url(repo: &str) -> Option<String> {
    let commits = newest_commit_url(repo)?;
    let base = commits.rsplit_once("/commits?")?.0;
    Some(format!("{base}/releases/latest"))
}

impl Backend {
    /// What the site a port lives on answers. It is not the HorizonMods server, and its "no" is about the repository.
    pub(super) fn ask_host(&self, address: String) -> Res<String> {
        let host = if address.starts_with("https://api.github.com/") { "GitHub" } else { "Codeberg" };
        self.deps.api.call(ApiRequest::get(address)).map_err(|e| match e.context.get(STATUS).map(String::as_str) {
            Some("404") => not_found(format!("This port's repository is no longer on {host}: it was deleted or made private. A copy that is installed keeps working.")),
            Some("403" | "429") => invalid(format!("{host} answers only so many questions an hour from one internet connection, and refuses more for now. Try again in an hour.")),
            Some(n) => invalid(format!("{host} could not answer ({n}). Try again later.")),
            None if e.message == UNREACHABLE => offline(format!("Can't reach {host}. Check your internet connection and try again.")),
            None => e,
        })
    }

    /// The latest release tag, when the repository publishes releases. Any failure means "no tag": the caller falls back to commits.
    fn latest_release_tag(&self, repo: &str) -> Option<String> {
        let body = self.ask_host(latest_release_url(repo)?).ok()?;
        let v: Value = serde_json::from_str(&body).ok()?;
        v["tag_name"].as_str().filter(|t| !t.is_empty() && t.len() <= 100).map(|t| format!("tag:{t}"))
    }

    /// What to remember about a repository now: the release tag if it has releases, else the newest commit.
    fn newest_marker(&self, repo: &str) -> Res<String> {
        match self.latest_release_tag(repo) {
            Some(tag) => Ok(tag),
            None => self.newest_commit(repo),
        }
    }

    fn newest_commit(&self, repo: &str) -> Res<String> {
        let api = newest_commit_url(repo).ok_or_else(|| invalid("HorizonMods cannot check this host for updates. Open the repository yourself now and then."))?;
        let body = self.ask_host(api)?;
        let v: Value = serde_json::from_str(&body).map_err(|_| invalid("The repository host sent something unexpected."))?;
        v[0]["sha"].as_str().filter(|s| !s.is_empty() && s.len() <= 64).map(str::to_owned).ok_or_else(|| invalid("That repository has no commits to follow."))
    }

    pub fn ports_followed(&self) -> Vec<Followed> {
        self.kv_json(FOLLOW_KEY).unwrap_or_default()
    }

    /// Remembers the repository's newest commit as what the person has now.
    pub fn ports_follow(&self, name: &str, url: &str) -> Res<Vec<Followed>> {
        let seen = self.newest_marker(url)?;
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
        let seen = self.newest_marker(url)?;
        let mut all = self.ports_followed();
        for f in all.iter_mut().filter(|f| f.url == url) {
            f.seen.clone_from(&seen);
        }
        self.set_kv_json(FOLLOW_KEY, &all)?;
        Ok(all)
    }

    /// Followed ports whose repository has a newer commit. A host that cannot be reached is skipped, not reported. A port that can
    /// be installed here but is not installed (it was taken off, or only tried once) is not reported: it is forgotten instead.
    pub fn ports_check(&self) -> Vec<PortUpdate> {
        let have: Vec<String> = self.port_list().into_iter().map(|p| p.url).collect();
        let gone: Vec<String> = self.ports_followed().into_iter().filter(|f| super::port_install::installable(&f.url) && !have.contains(&f.url)).map(|f| f.url).collect();
        for url in &gone {
            let _ = self.ports_unfollow(url);
        }
        self.ports_followed()
            .into_iter()
            .filter(|f| self.has_newer(f))
            .map(|f| PortUpdate { installable: super::port_install::installable(&f.url), name: f.name, url: f.url })
            .collect()
    }

    /// A follow that holds a release tag is compared with the latest tag (a repository that stopped publishing releases is left alone);
    /// one that holds a commit, as older follows do, is still compared by commit until the person marks it updated.
    fn has_newer(&self, f: &Followed) -> bool {
        if f.seen.starts_with("tag:") {
            return self.latest_release_tag(&f.url).is_some_and(|now| now != f.seen);
        }
        self.newest_commit(&f.url).is_ok_and(|now| now != f.seen)
    }

    pub fn ports_list(&self) -> Res<Ports> {
        let supported_names = ["windows", "linux"].iter().flat_map(|os| curated(os)).filter(|p| p.supported).map(|p| p.name).collect();
        Ok(Ports { gpu: host_gpu().clone(), items: curated(host_os()), supported_names })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_chosen_port_is_offered_on_windows() {
        let list = curated("windows");
        assert_eq!(list.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["larp"]);
        assert_eq!(list.iter().map(|p| p.installable).collect::<Vec<_>>(), [false]);
        assert_eq!(list.iter().map(|p| p.local).collect::<Vec<_>>(), [true]);
        assert!(curated("macos").is_empty());
        assert_eq!(curated("linux").iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["PengVIn"]);
        assert!(curated("linux")[0].installable);
    }

    #[test]
    fn the_release_address_follows_the_host() {
        assert_eq!(latest_release_url("https://github.com/a/b").unwrap(), "https://api.github.com/repos/a/b/releases/latest");
        assert_eq!(latest_release_url("https://codeberg.org/a/b").unwrap(), "https://codeberg.org/api/v1/repos/a/b/releases/latest");
        assert_eq!(latest_release_url("https://github.com/commits/b").unwrap(), "https://api.github.com/repos/commits/b/releases/latest");
        assert!(latest_release_url("https://evil.example/a/b").is_none());
    }

    #[test]
    fn a_pack_made_for_another_card_or_system_gets_a_note_and_a_fitting_one_does_not() {
        let amd = vendors(&["AMD Radeon RX 9060 XT".to_owned()]);
        let nv = Requires { gpu: vec!["nvidia".into()], os: vec![], ports: vec![] };
        assert_eq!(host_note(&nv, &amd, "windows", None).unwrap(), "made for NVIDIA graphics cards, this PC has AMD");
        let both = Requires { gpu: vec!["nvidia".into(), "amd".into()], os: vec!["windows".into()], ports: vec![] };
        assert!(host_note(&both, &amd, "windows", None).is_none());
        assert_eq!(host_note(&both, &amd, "linux", None).unwrap(), "made for windows, this PC runs linux");
        // unknown card: no guess
        assert!(host_note(&nv, &vendors(&[]), "windows", None).is_none());
        assert!(host_note(&Requires::default(), &amd, "linux", None).is_none());
    }

    #[test]
    fn a_pack_made_for_other_ports_warns_only_when_the_port_in_use_is_known_and_not_listed() {
        let req = Requires { ports: vec!["pengvin".into(), "pengvin2".into()], ..Requires::default() };
        let amd = vendors(&[]);
        assert_eq!(host_note(&req, &amd, "windows", Some("larp")).unwrap(), "made for PengVIn or Pengvin2, your game port is larp");
        assert!(host_note(&req, &amd, "windows", Some("pengvin2")).is_none());
        assert!(host_note(&req, &amd, "windows", None).is_none()); // no port in use or an unlisted launcher: no guess
        assert!(host_note(&Requires::default(), &amd, "windows", Some("pengvin2")).is_none()); // empty list means any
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
