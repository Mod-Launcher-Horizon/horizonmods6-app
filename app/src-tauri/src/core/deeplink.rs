//! `horizon://` links. They are parsed and validated here and only ever *shown* to the user; nothing installs from a link.
use super::{Res, require_ident, require_rev};
use crate::error::invalid;
use serde::Serialize;
use url::Url;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum DeepLink {
    Mod { ident: String },
    Install { ident: String, rev: Option<String> },
    Bundle { code: String },
    Auth { code: String, state: String },
    /// Where the browser sends you back after proving a repository: the Workshop.
    Workshop,
}

fn token_ok(s: &str, max: usize) -> bool {
    !s.is_empty() && s.len() <= max && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~'))
}

/// The 6 letters and digits a bundle is shared by, in capitals however they were typed.
pub fn share_code(raw: &str) -> Res<String> {
    let code = raw.trim().to_ascii_uppercase();
    if code.len() == 6 && code.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) { Ok(code) } else { Err(invalid("A bundle link needs a 6-character code.")) }
}

pub fn parse(raw: &str) -> Res<DeepLink> {
    if raw.contains("..") {
        return Err(invalid("That link is not valid."));
    }
    // "+" stands for itself in a version (1.6.1+b1); read as a form, a link would turn it into a space
    let url = Url::parse(&raw.replace('+', "%2B")).map_err(|_| invalid("That link is not a valid horizon:// link."))?;
    if url.scheme() != "horizon" {
        return Err(invalid("That link is not a horizon:// link."));
    }
    let segments: Vec<&str> = url.path().trim_matches('/').split('/').filter(|s| !s.is_empty()).collect();
    let query = |k: &str| url.query_pairs().find(|(n, _)| n == k).map(|(_, v)| v.into_owned());
    let ident = || -> Res<String> {
        let [owner, slug] = segments.as_slice() else { return Err(invalid("The link must name a mod as owner/name.")) };
        let ident = format!("{owner}/{slug}").to_ascii_lowercase(); // names are lower case; people and chat apps add capitals
        require_ident(&ident)?;
        Ok(ident)
    };
    match url.host_str() {
        Some("mod") => Ok(DeepLink::Mod { ident: ident()? }),
        Some("install") => {
            let rev = query("rev").map(|r| require_rev(&r).map(|v| v.to_string())).transpose()?;
            Ok(DeepLink::Install { ident: ident()?, rev })
        }
        Some("bundle") => match segments.as_slice() {
            [code] => Ok(DeepLink::Bundle { code: share_code(code)? }),
            _ => Err(invalid("A bundle link needs a 6-character code.")),
        },
        Some("workshop") => Ok(DeepLink::Workshop),
        Some("auth") => match (query("code"), query("state")) {
            (Some(code), Some(state)) if token_ok(&code, 512) && token_ok(&state, 128) => Ok(DeepLink::Auth { code, state }),
            _ => Err(invalid("The sign-in link is incomplete.")),
        },
        _ => Err(invalid("This horizon:// link is not one HorizonMods understands.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_links() {
        assert_eq!(parse("horizon://mod/marlow/low-tide").unwrap(), DeepLink::Mod { ident: "marlow/low-tide".into() });
        assert_eq!(parse("horizon://install/marlow/low-tide?rev=1.2.0").unwrap(), DeepLink::Install { ident: "marlow/low-tide".into(), rev: Some("1.2.0".into()) });
        for rev in ["1.6.1+b1", "1.6.1%2Bb1"] {
            assert_eq!(parse(&format!("horizon://install/marlow/low-tide?rev={rev}")).unwrap(), DeepLink::Install { ident: "marlow/low-tide".into(), rev: Some("1.6.1+b1".into()) });
        }
        assert_eq!(parse("horizon://mod/Marlow/Low-Tide").unwrap(), DeepLink::Mod { ident: "marlow/low-tide".into() });
        assert_eq!(parse("horizon://bundle/AB12CD").unwrap(), DeepLink::Bundle { code: "AB12CD".into() });
        assert_eq!(parse("horizon://bundle/ab12cd").unwrap(), DeepLink::Bundle { code: "AB12CD".into() });
        assert_eq!(parse("horizon://workshop").unwrap(), DeepLink::Workshop);
        assert_eq!(parse("horizon://auth?code=abc.def&state=xyz").unwrap(), DeepLink::Auth { code: "abc.def".into(), state: "xyz".into() });
    }

    #[test]
    fn hostile_links_are_rejected() {
        for bad in [
            "https://mod/marlow/low-tide",
            "horizon://mod/../etc/passwd",
            "horizon://mod/marlow",
            "horizon://mod/Marlow/Low Tide",
            "horizon://install/marlow/low-tide?rev=latest",
            "horizon://bundle/abc",
            "horizon://bundle/AB12CD/x",
            "horizon://bundle/AB%2F2C",
            "horizon://auth?code=a b&state=x",
            "horizon://run/calc",
            "horizon:///",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
