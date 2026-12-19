//! Opens a web address in the user's default browser. Only http(s) addresses are ever passed in.
use super::Res;
use crate::error::invalid;

/// `https://` anywhere, or plain `http://` to this PC only (`localhost` or `127.0.0.1`, optionally with a port): a prefix test would let
/// `http://localhost.example.com` through.
fn allowed(url: &str) -> bool {
    if url.chars().any(|c| c.is_control() || c == ' ') {
        return false;
    }
    if let Some(rest) = url.strip_prefix("https://") {
        return !rest.is_empty() && !rest.starts_with('/');
    }
    let Some(rest) = url.strip_prefix("http://") else { return false };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let (host, port) = authority.split_once(':').map_or((authority, ""), |(h, p)| (h, p));
    matches!(host, "localhost" | "127.0.0.1") && port.bytes().all(|b| b.is_ascii_digit())
}

pub fn open(url: &str) -> Res<()> {
    if !allowed(url) {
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

impl super::Backend {
    pub fn open_url(&self, url: &str) -> super::Res<()> {
        open(url)
    }
}

#[cfg(test)]
mod tests {
    use super::allowed;

    #[test]
    fn only_https_or_this_pc_over_http() {
        for ok in ["https://github.com/a/b", "http://localhost", "http://localhost:1420/x?y=1", "http://127.0.0.1:8080/auth"] {
            assert!(allowed(ok), "{ok}");
        }
        for bad in ["http://localhost.evil.com", "http://localhost@evil.com", "http://127.0.0.1.evil.com/", "http://example.com", "https://", "https:///x", "file:///C:/x", "javascript:alert(1)", "https://a b", "http://localhost:80a"] {
            assert!(!allowed(bad), "{bad}");
        }
    }
}
