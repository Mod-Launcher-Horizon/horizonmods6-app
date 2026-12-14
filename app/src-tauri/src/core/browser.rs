//! Opens a web address in the user's default browser. Only http(s) addresses are ever passed in.
use super::Res;
use crate::error::invalid;

pub fn open(url: &str) -> Res<()> {
    if !(url.starts_with("https://") || url.starts_with("http://localhost") || url.starts_with("http://127.0.0.1")) {
        return Err(invalid("Only web addresses can be opened."));
    }
    // Unit tests must never launch a real browser.
    if cfg!(test) {
        return Ok(());
    }
    // No shell is involved, so the address cannot be read as a command.
    #[cfg(windows)]
    let mut cmd = std::process::Command::new("rundll32");
    #[cfg(windows)]
    cmd.args(["url.dll,FileProtocolHandler", url]);
    #[cfg(not(windows))]
    let mut cmd = std::process::Command::new("xdg-open");
    #[cfg(not(windows))]
    cmd.arg(url);
    cmd.spawn()
        .map(|_| ())
        .map_err(|_| invalid("Could not open your browser. Open the HorizonMods website and sign in there."))
}
