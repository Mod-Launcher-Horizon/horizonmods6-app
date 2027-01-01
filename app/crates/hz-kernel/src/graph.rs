//! Dependency resolution, clash detection and Sequence (load order) sorting.
use semver::{Version, VersionReq};
use std::collections::{BTreeMap, BTreeSet};

/// A range of versions as npm writes them. A version lies in it when one of its alternatives (`||`) takes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Range(Vec<VersionReq>);

impl Range {
    pub fn any() -> Self {
        Self(vec![VersionReq::STAR])
    }

    pub fn matches(&self, rev: &Version) -> bool {
        self.0.iter().any(|r| r.matches(rev))
    }
}

impl std::fmt::Display for Range {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (i, r) in self.0.iter().enumerate() {
            write!(f, "{}{r}", if i == 0 { "" } else { " || " })?;
        }
        Ok(())
    }
}

/// Parses an npm-style range: "^1.0.0", ">=1 <2", "1.0.0 - 2.0.0", "^1 || ^2", "v1.2.0", "*", "". The checks on the server take
/// these (the `semver` package), so a pack that got that far must be read here too. A bare "1.2.0" means "^1.2.0".
pub fn parse_range(raw: &str) -> Result<Range, semver::Error> {
    raw.split("||").map(alternative).collect::<Result<_, _>>().map(Range)
}

fn alternative(raw: &str) -> Result<VersionReq, semver::Error> {
    if let [from, "-", to] = raw.split_whitespace().collect::<Vec<_>>()[..] {
        return VersionReq::parse(&format!("{}, {}", comparator(&format!(">={from}")), comparator(&format!("<={to}"))));
    }
    let mut parts: Vec<String> = Vec::new();
    let mut pending_op = String::new();
    for tok in raw.split_whitespace() {
        if tok.chars().all(is_op) {
            pending_op.push_str(tok);
        } else {
            parts.push(comparator(&format!("{pending_op}{tok}")));
            pending_op.clear();
        }
    }
    if !pending_op.is_empty() {
        parts.push(pending_op);
    }
    if parts.is_empty() {
        return Ok(VersionReq::STAR);
    }
    VersionReq::parse(&parts.join(", "))
}

fn is_op(c: char) -> bool {
    matches!(c, '<' | '>' | '=' | '^' | '~')
}

/// One comparator in the spelling the `semver` crate knows: no "v" before the number, "~" for "~>", and nothing before a "*" that
/// takes every version anyway.
fn comparator(tok: &str) -> String {
    let (op, version) = tok.split_at(tok.find(|c| !is_op(c)).unwrap_or(tok.len()));
    let version = version.strip_prefix('v').filter(|v| v.starts_with(|c: char| c.is_ascii_digit())).unwrap_or(version);
    match (op, version) {
        ("^" | "~" | ">=" | "<=" | "=", "*" | "x" | "X") => "*".to_owned(),
        ("~>", _) => format!("~{version}"),
        ("==", _) => format!("={version}"),
        _ => format!("{op}{version}"),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Need {
    pub ident: String,
    pub range: Range,
}

/// One installable version of a pack as known to the catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub ident: String,
    pub rev: Version,
    pub needs: Vec<Need>,
    pub clashes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GraphError {
    #[error("{ident} is not in the catalog (needed by {needed_by})")]
    Missing { ident: String, needed_by: String },
    #[error("no version of {ident} satisfies {range} (needed by {needed_by})")]
    Unsatisfiable { ident: String, range: String, needed_by: String },
    #[error("dependency cycle: {}", .path.join(" -> "))]
    Cycle { path: Vec<String> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// Dependencies come before their dependents.
    pub order: Vec<Candidate>,
    pub clashes: Vec<(String, String)>,
}

const REQUESTED: &str = "(requested)";

/// Greedy resolution: highest version satisfying every range seen so far.
// shortcut: no backtracking; a later range that rejects an earlier pick is
// reported as Unsatisfiable. Upgrade if real catalogs show such conflicts.
pub fn resolve(roots: &[String], catalog: &[Candidate]) -> Result<Plan, GraphError> {
    let mut chosen: BTreeMap<String, &Candidate> = BTreeMap::new();
    let mut ranges: BTreeMap<String, Vec<Range>> = BTreeMap::new();
    let mut queue: Vec<(String, Range, String)> =
        roots.iter().rev().map(|r| (r.clone(), Range::any(), REQUESTED.to_owned())).collect();

    while let Some((ident, range, by)) = queue.pop() {
        let seen = ranges.entry(ident.clone()).or_default();
        seen.push(range.clone());
        if let Some(c) = chosen.get(&ident) {
            if !range.matches(&c.rev) {
                return Err(GraphError::Unsatisfiable { ident, range: range.to_string(), needed_by: by });
            }
            continue;
        }
        let versions: Vec<&Candidate> = catalog.iter().filter(|c| c.ident == ident).collect();
        if versions.is_empty() {
            return Err(GraphError::Missing { ident, needed_by: by });
        }
        let pick = versions
            .into_iter()
            .filter(|c| seen.iter().all(|r| r.matches(&c.rev)))
            .max_by(|a, b| a.rev.cmp(&b.rev));
        let Some(pick) = pick else {
            return Err(GraphError::Unsatisfiable { ident, range: range.to_string(), needed_by: by });
        };
        chosen.insert(ident.clone(), pick);
        for n in pick.needs.iter().rev() {
            queue.push((n.ident.clone(), n.range.clone(), ident.clone()));
        }
    }

    let order = topo(roots, &chosen)?;
    let clashes = find_clashes(&order);
    Ok(Plan { order, clashes })
}

fn topo(roots: &[String], chosen: &BTreeMap<String, &Candidate>) -> Result<Vec<Candidate>, GraphError> {
    let mut out = Vec::new();
    let mut done = BTreeSet::new();
    let mut stack = Vec::new();
    for r in roots {
        visit(r, chosen, &mut done, &mut stack, &mut out)?;
    }
    Ok(out)
}

fn visit(
    ident: &str,
    chosen: &BTreeMap<String, &Candidate>,
    done: &mut BTreeSet<String>,
    stack: &mut Vec<String>,
    out: &mut Vec<Candidate>,
) -> Result<(), GraphError> {
    if done.contains(ident) {
        return Ok(());
    }
    if let Some(i) = stack.iter().position(|s| s == ident) {
        let mut path = stack[i..].to_vec();
        path.push(ident.to_owned());
        return Err(GraphError::Cycle { path });
    }
    let Some(c) = chosen.get(ident) else { return Ok(()) };
    stack.push(ident.to_owned());
    for n in &c.needs {
        visit(&n.ident, chosen, done, stack, out)?;
    }
    stack.pop();
    done.insert(ident.to_owned());
    out.push((*c).clone());
    Ok(())
}

/// Pairs (a, b) where `a` declares a clash with `b` and both are present.
pub fn find_clashes(set: &[Candidate]) -> Vec<(String, String)> {
    let present: BTreeSet<&str> = set.iter().map(|c| c.ident.as_str()).collect();
    set.iter()
        .flat_map(|c| c.clashes.iter().filter(|x| present.contains(x.as_str())).map(|x| (c.ident.clone(), x.clone())))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeqItem {
    pub ident: String,
    /// Idents that must load before this one; unknown idents are ignored.
    pub after: Vec<String>,
}

/// Stable topological sort: among items whose prerequisites are placed, the one
/// earliest in the given (user) order goes first, so free items keep their place.
pub fn sequence(items: &[SeqItem]) -> Result<Vec<String>, GraphError> {
    let index: BTreeMap<&str, usize> = items.iter().enumerate().map(|(i, s)| (s.ident.as_str(), i)).collect();
    let deps: Vec<Vec<usize>> =
        items.iter().map(|s| s.after.iter().filter_map(|a| index.get(a.as_str()).copied()).collect()).collect();
    let mut placed = vec![false; items.len()];
    let mut out = Vec::with_capacity(items.len());
    while out.len() < items.len() {
        let next = (0..items.len()).find(|&i| !placed[i] && deps[i].iter().all(|&d| placed[d]));
        let Some(i) = next else {
            let remaining: Vec<usize> = (0..items.len()).filter(|&i| !placed[i]).collect();
            return Err(GraphError::Cycle { path: cycle_among(&remaining, &deps, items) });
        };
        placed[i] = true;
        out.push(items[i].ident.clone());
    }
    Ok(out)
}

/// Every stuck node still has an unplaced prerequisite, so walking those must loop.
fn cycle_among(stuck: &[usize], deps: &[Vec<usize>], items: &[SeqItem]) -> Vec<String> {
    let mut walk = vec![stuck[0]];
    loop {
        let cur = walk[walk.len() - 1];
        let Some(&next) = deps[cur].iter().find(|d| stuck.contains(d)) else { return Vec::new() };
        if let Some(p) = walk.iter().position(|&w| w == next) {
            let mut path: Vec<String> = walk[p..].iter().map(|&i| items[i].ident.clone()).collect();
            path.push(items[next].ident.clone());
            return path;
        }
        walk.push(next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(ident: &str, rev: &str, needs: &[(&str, &str)], clashes: &[&str]) -> Candidate {
        Candidate {
            ident: ident.into(),
            rev: rev.parse().unwrap(),
            needs: needs.iter().map(|(i, r)| Need { ident: (*i).into(), range: parse_range(r).unwrap() }).collect(),
            clashes: clashes.iter().map(|s| (*s).into()).collect(),
        }
    }
    fn roots(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).into()).collect()
    }
    fn idents(p: &Plan) -> Vec<&str> {
        p.order.iter().map(|c| c.ident.as_str()).collect()
    }

    #[test]
    fn ranges() {
        assert!(parse_range("^1.0.0").unwrap().matches(&"1.4.0".parse().unwrap()));
        assert!(parse_range(">=1.0.0 <2.0.0").unwrap().matches(&"1.9.0".parse().unwrap()));
        assert!(!parse_range(">= 1.0.0 < 2.0.0").unwrap().matches(&"2.0.0".parse().unwrap()));
        assert!(parse_range("").is_ok());
        assert!(parse_range("*").is_ok());
        assert!(parse_range("not a range").is_err());
    }

    #[test]
    fn every_way_npm_writes_a_range_is_read() {
        for (range, yes, no) in [
            ("^1.0.0 || ^3.0.0", "3.2.0", "2.0.0"),
            ("^1||>=3 <4", "1.9.0", "4.0.0"),
            ("1.0.0 - 2.1.0", "2.1.0", "2.1.1"),
            ("1.0 - 2", "2.9.9", "3.0.0"),
            ("v1.2.0", "1.2.0", "2.0.0"),
            ("^v1.2.0", "1.3.0", "1.1.0"),
            ("~>1.2.0", "1.2.9", "1.3.0"),
            ("== 1.2.0", "1.2.0", "1.2.1"),
            ("^ 1.2.0", "1.3.0", "2.0.0"),
        ] {
            let r = parse_range(range).unwrap();
            assert!(r.matches(&yes.parse().unwrap()) && !r.matches(&no.parse().unwrap()), "{range}");
        }
        assert!(["||", ">=*", "~x", "^*", "1 || *"].iter().all(|r| parse_range(r).unwrap().matches(&"7.0.0".parse().unwrap())));
        assert!(["1 || latest", "^1 | ^2", "version 1", "-", "1 - ", "^"].iter().all(|r| parse_range(r).is_err()));
    }

    #[test]
    fn picks_highest_and_orders_deps_first() {
        let cat = vec![
            cand("a/app", "1.0.0", &[("a/lib", "^1.0.0")], &[]),
            cand("a/lib", "1.0.0", &[], &[]),
            cand("a/lib", "1.2.0", &[], &[]),
            cand("a/lib", "2.0.0", &[], &[]),
        ];
        let p = resolve(&roots(&["a/app"]), &cat).unwrap();
        assert_eq!(idents(&p), ["a/lib", "a/app"]);
        assert_eq!(p.order[0].rev.to_string(), "1.2.0");
    }

    #[test]
    fn missing_and_unsatisfiable() {
        let cat = vec![cand("a/app", "1.0.0", &[("a/lib", "^3.0.0")], &[]), cand("a/lib", "1.0.0", &[], &[])];
        assert!(matches!(resolve(&roots(&["a/app"]), &cat), Err(GraphError::Unsatisfiable { .. })));
        assert!(matches!(resolve(&roots(&["a/nope"]), &cat), Err(GraphError::Missing { .. })));
    }

    #[test]
    fn later_range_rejecting_earlier_pick_is_reported() {
        let cat = vec![
            cand("a/x", "1.0.0", &[("a/lib", "^1.0.0")], &[]),
            cand("a/y", "1.0.0", &[("a/lib", "^2.0.0")], &[]),
            cand("a/lib", "1.0.0", &[], &[]),
            cand("a/lib", "2.0.0", &[], &[]),
        ];
        // x pins lib to 1.x first (queue is depth-first), y then conflicts.
        assert!(matches!(resolve(&roots(&["a/x", "a/y"]), &cat), Err(GraphError::Unsatisfiable { .. })));
    }

    #[test]
    fn detects_cycle() {
        let cat = vec![cand("a/x", "1.0.0", &[("a/y", "*")], &[]), cand("a/y", "1.0.0", &[("a/x", "*")], &[])];
        match resolve(&roots(&["a/x"]), &cat) {
            Err(GraphError::Cycle { path }) => assert_eq!(path, ["a/x", "a/y", "a/x"]),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn reports_clashes() {
        let cat = vec![cand("a/x", "1.0.0", &[("a/y", "*")], &["a/y"]), cand("a/y", "1.0.0", &[], &[])];
        let p = resolve(&roots(&["a/x"]), &cat).unwrap();
        assert_eq!(p.clashes, [("a/x".to_owned(), "a/y".to_owned())]);
    }

    fn item(i: &str, after: &[&str]) -> SeqItem {
        SeqItem { ident: i.into(), after: after.iter().map(|s| (*s).into()).collect() }
    }

    #[test]
    fn sequence_keeps_user_order_when_free() {
        let v = [item("c", &[]), item("a", &["b"]), item("b", &[]), item("d", &["ghost"])];
        assert_eq!(sequence(&v).unwrap(), ["c", "b", "a", "d"]);
        let free = [item("z", &[]), item("m", &[]), item("a", &[])];
        assert_eq!(sequence(&free).unwrap(), ["z", "m", "a"]);
    }

    #[test]
    fn sequence_cycle() {
        let v = [item("a", &["b"]), item("b", &["a"]), item("c", &[])];
        match sequence(&v) {
            Err(GraphError::Cycle { path }) => assert_eq!(path, ["a", "b", "a"]),
            other => panic!("{other:?}"),
        }
    }
}
