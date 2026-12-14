//! What this computer is, so a pack made for another graphics card or system can say so. The card is read from the system
//! once (no account data, nothing leaves the PC).
use hz_pack::manifest::Requires;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gpu {
    pub nvidia: bool,
    pub amd: bool,
    pub names: Vec<String>,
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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn gpu_vendors_come_from_the_adapter_names() {
        let g = vendors(&["AMD Radeon RX 9060 XT".to_owned(), "Microsoft Basic Display Adapter".to_owned()]);
        assert!(g.amd && !g.nvidia);
        let g = vendors(&["NVIDIA GeForce RTX 4070".to_owned()]);
        assert!(g.nvidia && !g.amd);
        let g = vendors(&[]);
        assert!(!g.nvidia && !g.amd);
    }
}
