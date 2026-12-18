//! SPDX licence expressions, checked against the same pinned list as the TypeScript validator (contracts/src/spdx.ts):
//! shared/contracts/data/spdx.json. Ids and operators are matched exactly; deprecated ids, NONE and NOASSERTION are refused.
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

#[derive(Deserialize)]
struct Data {
    licenses: BTreeMap<String, bool>,
    deprecated: BTreeSet<String>,
    exceptions: BTreeSet<String>,
}

static DATA: LazyLock<Data> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../../../shared/contracts/data/spdx.json")).expect("shared/contracts/data/spdx.json is valid"));

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpdxExpr {
    Licence { id: String, plus: bool, exception: Option<String>, reference: bool },
    And(Vec<SpdxExpr>),
    Or(Vec<SpdxExpr>),
}

fn tokens(text: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for (i, c) in text.char_indices() {
        if c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-') {
            cur.push(c);
            continue;
        }
        if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        match c {
            '(' | ')' => out.push(c.to_string()),
            c if c.is_whitespace() => {}
            _ => return Err(format!("unexpected character at {}", i + 1)),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    Ok(out)
}

struct Parser {
    t: Vec<String>,
    i: usize,
}

impl Parser {
    fn peek(&self) -> Option<&str> {
        self.t.get(self.i).map(String::as_str)
    }
    fn next(&mut self) -> Option<String> {
        let t = self.t.get(self.i).cloned();
        self.i += 1;
        t
    }
    fn or(&mut self) -> Result<SpdxExpr, String> {
        let mut items = vec![self.and()?];
        while self.peek() == Some("OR") {
            self.i += 1;
            items.push(self.and()?);
        }
        Ok(if items.len() == 1 { items.remove(0) } else { SpdxExpr::Or(items) })
    }
    fn and(&mut self) -> Result<SpdxExpr, String> {
        let mut items = vec![self.atom()?];
        while self.peek() == Some("AND") {
            self.i += 1;
            items.push(self.atom()?);
        }
        Ok(if items.len() == 1 { items.remove(0) } else { SpdxExpr::And(items) })
    }
    fn atom(&mut self) -> Result<SpdxExpr, String> {
        let t = self.next().ok_or("the expression ends too early")?;
        if t == "(" {
            let e = self.or()?;
            if self.next().as_deref() != Some(")") {
                return Err("a bracket is not closed".into());
            }
            return Ok(e);
        }
        if matches!(t.as_str(), ")" | "AND" | "OR" | "WITH") {
            return Err(format!("unexpected {t}"));
        }
        let plus = t.ends_with('+');
        let id = t.strip_suffix('+').unwrap_or(&t).to_owned();
        let reference = id.strip_prefix("LicenseRef-").is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-'));
        if !reference {
            if DATA.deprecated.contains(&id) {
                return Err(format!("{id} is a deprecated SPDX id; use the -only or -or-later form"));
            }
            if !DATA.licenses.contains_key(&id) {
                return Err(format!("{id} is not an SPDX licence id (ids are case-sensitive)"));
            }
        } else if plus {
            return Err("a LicenseRef cannot have +".into());
        }
        let mut exception = None;
        if self.peek() == Some("WITH") {
            self.i += 1;
            let x = self.next();
            match x {
                Some(x) if DATA.exceptions.contains(&x) => exception = Some(x),
                x => return Err(format!("{} is not an SPDX exception id", x.as_deref().unwrap_or("nothing"))),
            }
        }
        Ok(SpdxExpr::Licence { id, plus, exception, reference })
    }
}

static BY_LOWER: LazyLock<BTreeMap<String, &'static str>> =
    LazyLock::new(|| DATA.licenses.keys().filter(|id| !DATA.deprecated.contains(*id)).map(|id| (id.to_ascii_lowercase(), id.as_str())).collect());

/// The one licence id a person most likely meant when they wrote a name instead ("MIT License" → MIT, "mit" → MIT,
/// "Apache 2.0" → Apache-2.0, "CC BY 4.0" → CC-BY-4.0), or None. Same rules as the TypeScript twin's `suggestSpdx`.
pub fn suggest(raw: &str) -> Option<&'static str> {
    let text = raw.trim();
    let base = text.split_whitespace().filter(|w| !matches!(w.to_ascii_lowercase().as_str(), "the" | "license" | "licence")).collect::<Vec<_>>().join(" ");
    for c in [text, base.as_str()] {
        if c.is_empty() {
            continue;
        }
        for v in [c.to_owned(), c.replace(' ', "-")] {
            if let Some(id) = BY_LOWER.get(&v.to_ascii_lowercase()).filter(|id| **id != text) {
                return Some(id);
            }
        }
    }
    None
}

/// Parses and checks an expression, or says why it is not a valid SPDX expression (with a guess, if there is one).
pub fn parse(raw: &str) -> Result<SpdxExpr, String> {
    parse_exact(raw).map_err(|e| match suggest(raw) {
        Some(id) => format!("{e}; did you mean {id}?"),
        None => e,
    })
}

fn parse_exact(raw: &str) -> Result<SpdxExpr, String> {
    let t = tokens(raw.trim())?;
    if t.is_empty() {
        return Err("empty licence".into());
    }
    let mut p = Parser { t, i: 0 };
    let e = p.or()?;
    if let Some(rest) = p.peek() {
        let lower = rest.to_ascii_lowercase();
        return Err(if matches!(lower.as_str(), "and" | "or" | "with") { format!("write {rest} as {}", rest.to_ascii_uppercase()) } else { format!("unexpected {rest}") });
    }
    Ok(e)
}

/// Open source: OSI-approved, where any branch of an OR and every part of an AND must be.
pub fn is_osi(e: &SpdxExpr) -> bool {
    match e {
        SpdxExpr::Licence { id, reference, .. } => !reference && DATA.licenses.get(id) == Some(&true),
        SpdxExpr::And(items) => items.iter().all(is_osi),
        SpdxExpr::Or(items) => items.iter().any(is_osi),
    }
}

/// Every licence id in the expression (LicenseRef ids included), left to right.
pub fn ids(e: &SpdxExpr) -> Vec<&str> {
    match e {
        SpdxExpr::Licence { id, .. } => vec![id.as_str()],
        SpdxExpr::And(items) | SpdxExpr::Or(items) => items.iter().flat_map(ids).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_what_the_typescript_twin_accepts() {
        for e in ["MIT", "GPL-3.0-or-later", "Apache-2.0 WITH LLVM-exception", "(MIT OR Apache-2.0) AND CC0-1.0", "LicenseRef-Mine", "GPL-2.0-only+", "MIT OR (BSD-3-Clause AND Zlib)"] {
            assert!(parse(e).is_ok(), "{e}: {:?}", parse(e));
        }
    }

    #[test]
    fn refuses_with_the_same_reasons() {
        for (e, why) in [
            ("", "empty"), ("MIT License", "unexpected License"), ("mit", "case-sensitive"), ("GPL-3.0", "deprecated"), ("MIT OR", "too early"), ("(MIT", "not closed"),
            ("MIT and Apache-2.0", "write and as AND"), ("MIT WITH Nope", "exception"), ("NOASSERTION", "not an SPDX"), ("MIT)", "unexpected"), ("MIT/Apache", "unexpected character"),
        ] {
            let err = parse(e).expect_err(e);
            assert!(err.contains(why), "{e}: {err}");
        }
    }

    #[test]
    fn suggests_the_id_for_a_name() {
        for (e, id) in [("MIT License", "MIT"), ("mit", "MIT"), ("Apache 2.0", "Apache-2.0"), ("Apache License 2.0", "Apache-2.0"), ("CC BY 4.0", "CC-BY-4.0"), ("the MIT licence", "MIT")] {
            assert_eq!(suggest(e), Some(id), "{e}");
            assert!(parse(e).expect_err(e).ends_with(&format!("did you mean {id}?")), "{e}");
        }
        assert_eq!(suggest("MIT"), None);
        assert_eq!(suggest("my own terms"), None);
        assert_eq!(suggest("GPL-3.0"), None, "deprecated: the error already names the -only and -or-later forms");
    }

    #[test]
    fn tells_open_source_apart() {
        let osi = |e: &str| is_osi(&parse(e).unwrap());
        assert!(osi("MIT") && osi("GPL-3.0-only") && osi("CC-BY-4.0 OR MIT") && osi("Apache-2.0 WITH LLVM-exception"));
        assert!(!osi("CC-BY-4.0") && !osi("LicenseRef-Mine") && !osi("CC-BY-4.0 AND MIT"));
        assert_eq!(ids(&parse("(MIT OR Apache-2.0) AND CC0-1.0").unwrap()), ["MIT", "Apache-2.0", "CC0-1.0"]);
    }
}
