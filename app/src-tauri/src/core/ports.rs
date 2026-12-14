//! Community "ports" that let the game run on a PC, as listed by the public PortRadar site. HorizonMods only lists them and
//! opens their repository page: it never downloads or starts them, and it sends no account data to that site.
use super::api::ApiRequest;
use super::{Backend, Res};
use serde::Serialize;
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

/// Windows ports only, with a web address we are willing to open. The list is someone else's data: every field is bounded.
pub(crate) fn parse_ports(body: &str) -> Vec<Port> {
    let Ok(v) = serde_json::from_str::<Value>(body) else { return Vec::new() };
    v["builds"]
        .as_array()
        .map(|a| a.as_slice())
        .unwrap_or_default()
        .iter()
        .filter(|b| b["platform"] == "windows")
        .filter_map(|b| {
            let url = text(b, "url", 300);
            let ok = url.starts_with("https://") && !url.contains(char::is_whitespace);
            let name = text(b, "name", 60);
            (ok && !name.is_empty()).then(|| Port {
                name,
                authors: text(b, "authors", 80),
                url,
                nvidia: b["nvidia"] == true,
                amd: b["amd"] == true,
                notes: text(b, "notes", 200),
            })
        })
        .collect()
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

#[cfg(not(windows))]
fn gpu_names() -> Vec<String> {
    Vec::new()
}

impl Backend {
    pub fn ports_list(&self) -> Res<Ports> {
        let body = self.deps.api.call(ApiRequest::get(LIST_URL.to_owned()))?;
        Ok(Ports { gpu: vendors(&gpu_names()), items: parse_ports(&body) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_windows_ports_with_a_safe_address_are_listed_and_fields_are_bounded() {
        let body = r#"{"builds":[
          {"platform":"windows","name":"a","authors":"x","url":"https://github.com/x/a","nvidia":true,"amd":false,"notes":""},
          {"platform":"macos","name":"m","authors":"x","url":"https://github.com/x/m","nvidia":false,"amd":false},
          {"platform":"windows","name":"b","authors":"y","url":"javascript:alert(1)","nvidia":true,"amd":true},
          {"platform":"windows","name":"c","authors":"y","url":"http://example.com/c","nvidia":true,"amd":true},
          {"platform":"windows","name":"","authors":"y","url":"https://github.com/y/c","nvidia":true,"amd":true},
          {"platform":"windows","name":"d","authors":"z","url":"https://git.example/z/d","amd":true,"notes":"fine"}]}"#;
        let p = parse_ports(body);
        assert_eq!(p.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["a", "d"]);
        assert!(p[0].nvidia && !p[0].amd && !p[1].nvidia && p[1].amd);
        assert!(parse_ports("not json").is_empty());
        let long = format!(r#"{{"builds":[{{"platform":"windows","name":"{}","url":"https://a.b/c"}}]}}"#, "n".repeat(500));
        assert_eq!(parse_ports(&long)[0].name.len(), 60);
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
