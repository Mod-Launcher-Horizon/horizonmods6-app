//! Minimal parser for Valve's text KeyValues format (libraryfolders.vdf, appmanifest_*.acf).

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kv {
    Str(String),
    Map(Vec<(String, Kv)>),
}

impl Kv {
    pub fn get(&self, key: &str) -> Option<&Kv> {
        match self {
            Kv::Map(items) => items.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v),
            Kv::Str(_) => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Kv::Str(s) => Some(s),
            Kv::Map(_) => None,
        }
    }

    pub fn entries(&self) -> &[(String, Kv)] {
        match self {
            Kv::Map(items) => items,
            Kv::Str(_) => &[],
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Tok {
    Text(String),
    Open,
    Close,
}

const MAX_DEPTH: usize = 32;

fn tokenize(src: &str) -> Result<Vec<Tok>, String> {
    let mut out = Vec::new();
    let mut it = src.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            c if c.is_whitespace() => {}
            '{' => out.push(Tok::Open),
            '}' => out.push(Tok::Close),
            '/' if it.peek() == Some(&'/') => {
                for n in it.by_ref() {
                    if n == '\n' {
                        break;
                    }
                }
            }
            '"' => {
                let mut s = String::new();
                loop {
                    match it.next().ok_or("unterminated string")? {
                        '"' => break,
                        '\\' => s.push(match it.next().ok_or("unterminated escape")? {
                            'n' => '\n',
                            't' => '\t',
                            other => other,
                        }),
                        ch => s.push(ch),
                    }
                }
                out.push(Tok::Text(s));
            }
            other => return Err(format!("unexpected character {other:?}")),
        }
    }
    Ok(out)
}

/// Parses a document; the top level is treated as an implicit map.
pub fn parse(src: &str) -> Result<Kv, String> {
    let toks = tokenize(src)?;
    let mut pos = 0;
    let map = parse_map(&toks, &mut pos, 0)?;
    if pos != toks.len() {
        return Err("unbalanced braces".into());
    }
    Ok(map)
}

fn parse_map(toks: &[Tok], pos: &mut usize, depth: usize) -> Result<Kv, String> {
    if depth > MAX_DEPTH {
        return Err("nesting too deep".into());
    }
    let mut items = Vec::new();
    while let Some(tok) = toks.get(*pos) {
        let key = match tok {
            Tok::Close => break,
            Tok::Text(k) => k.clone(),
            Tok::Open => return Err("unexpected '{'".into()),
        };
        *pos += 1;
        match toks.get(*pos) {
            Some(Tok::Text(v)) => {
                items.push((key, Kv::Str(v.clone())));
                *pos += 1;
            }
            Some(Tok::Open) => {
                *pos += 1;
                let inner = parse_map(toks, pos, depth + 1)?;
                if toks.get(*pos) != Some(&Tok::Close) {
                    return Err("missing '}'".into());
                }
                *pos += 1;
                items.push((key, inner));
            }
            _ => return Err(format!("key {key:?} has no value")),
        }
    }
    Ok(Kv::Map(items))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nested_with_comments_and_escapes() {
        let kv = parse("// c\n\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Steam\"\n\t\t\"apps\" { \"1\" \"2\" }\n\t}\n}").unwrap();
        let zero = kv.get("libraryfolders").unwrap().get("0").unwrap();
        assert_eq!(zero.get("path").unwrap().as_str(), Some("C:\\Steam"));
        assert_eq!(zero.get("APPS").unwrap().entries().len(), 1);
    }

    #[test]
    fn rejects_malformed() {
        for bad in ["\"a\"", "\"a\" {", "\"a\" { \"b\" \"c\" } }", "bare", "\"x"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        let deep = format!("{}{}", "\"a\" {".repeat(40), "}".repeat(40));
        assert!(parse(&deep).is_err());
    }
}
