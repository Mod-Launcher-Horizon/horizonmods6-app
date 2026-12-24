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

/// The address as the browser gets it: parsed and written out again by `url`, never with a user name or password, and with the marks
/// a shell reads (`^`, `|`, `"`, `<`, `>`, backquote, braces) and a `%` that starts no escape percent-encoded. rundll32 hands the
/// address to the shell's URL handling, which must not see them raw.
fn clean(url: &str) -> Option<String> {
    if !allowed(url) {
        return None;
    }
    let u = url::Url::parse(url).ok()?;
    let host_ok = match u.scheme() {
        "https" => u.host_str().is_some(),
        "http" => matches!(u.host_str(), Some("localhost" | "127.0.0.1")),
        _ => false,
    };
    if !host_ok || !u.username().is_empty() || u.password().is_some() {
        return None;
    }
    // `url` leaves these as they are in a query or fragment
    let b = u.as_str().as_bytes();
    let mut out = String::with_capacity(b.len());
    for (i, &c) in b.iter().enumerate() {
        match c {
            b'%' if b.get(i + 1..i + 3).is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit)) => out.push('%'),
            b'%' | b'^' | b'|' | b'"' | b'<' | b'>' | b'`' | b'{' | b'}' => out.push_str(&format!("%{c:02X}")),
            _ => out.push(char::from(c)),
        }
    }
    Some(out)
}

pub fn open(url: &str) -> Res<()> {
    let Some(url) = clean(url) else {
        return Err(invalid("Only web addresses can be opened."));
    };
    // Unit tests must never launch a real browser.
    if cfg!(test) {
        return Ok(());
    }
    // No shell is involved, so the address cannot be read as a command.
    #[cfg(windows)]
    let mut cmd = std::process::Command::new("rundll32");
    #[cfg(windows)]
    cmd.args(["url.dll,FileProtocolHandler", url.as_str()]);
    #[cfg(not(windows))]
    let mut cmd = std::process::Command::new("xdg-open");
    #[cfg(not(windows))]
    hz_locate::launch::without_appimage(cmd.arg(&url));
    cmd.spawn()
        .map(|mut child| {
            // collected when it ends; it would stay listed as a dead process otherwise
            std::thread::spawn(move || child.wait());
        })
        .map_err(|_| invalid("Could not open your browser. Open the HorizonMods website and sign in there."))
}

impl super::Backend {
    pub fn open_url(&self, url: &str) -> super::Res<()> {
        open(url)
    }
}

#[cfg(test)]
mod tests {
    use super::{allowed, clean};

    #[test]
    fn only_https_or_this_pc_over_http() {
        for ok in ["https://github.com/a/b", "http://localhost", "http://localhost:1420/x?y=1", "http://127.0.0.1:8080/auth"] {
            assert!(allowed(ok), "{ok}");
        }
        for bad in ["http://localhost.evil.com", "http://localhost@evil.com", "http://127.0.0.1.evil.com/", "http://example.com", "https://", "https:///x", "file:///C:/x", "javascript:alert(1)", "https://a b", "http://localhost:80a"] {
            assert!(!allowed(bad), "{bad}");
        }
    }

    #[test]
    fn the_browser_gets_the_address_written_out_again_with_shell_marks_encoded() {
        assert_eq!(clean("https://example.com/a?q=1^2|3&x=%ZZ%41&y={z}").as_deref(), Some("https://example.com/a?q=1%5E2%7C3&x=%25ZZ%41&y=%7Bz%7D"));
        assert_eq!(clean("https://example.com/\"<x>").as_deref(), Some("https://example.com/%22%3Cx%3E"));
        assert_eq!(clean("https://Example.com").as_deref(), Some("https://example.com/"));
        assert_eq!(clean("http://localhost:1420/x?y=1").as_deref(), Some("http://localhost:1420/x?y=1"));
        for bad in ["https://user:pw@example.com/", "https://user@example.com/", "http://example.com", "file:///C:/x"] {
            assert_eq!(clean(bad), None, "{bad}");
        }
    }
}
