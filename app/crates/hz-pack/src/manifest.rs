//! `pack.json` types and validation; the rules mirror contracts/src/pack.ts and share its issue codes.
use crate::safe_path::is_safe_rel_path;
use hz_kernel::graph::parse_range;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::LazyLock;

/// The licences a pack may declare (SPDX identifiers). The list is shared with the TypeScript validator.
pub static LICENCES: LazyLock<Vec<String>> = LazyLock::new(|| serde_json::from_str(include_str!("../../../../shared/contracts/licences.json")).expect("licences.json is a list of strings"));

pub const DEST_ROOT: &str = "game:/horizon/";
const FIRST_PARTY: &str = "by horizonmods";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PackClass {
    Plugin,
    Asset,
    Hook,
    Bundle,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Credit {
    pub who: String,
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub game: String,
    pub builds: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Need {
    pub ident: String,
    pub range: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Place {
    pub src: String,
    pub dest: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EntryKind {
    Pulse,
    Script,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub file: String,
    pub kind: EntryKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum TunableKind {
    Toggle { default: bool },
    Number { default: f64, min: f64, max: f64 },
    Choice { choices: Vec<String>, default: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tunable {
    pub key: String,
    pub label: String,
    #[serde(flatten)]
    pub kind: TunableKind,
}

/// What a pack is made for; empty lists mean any. The app warns, it never refuses.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Requires {
    #[serde(default)]
    pub gpu: Vec<String>,
    #[serde(default)]
    pub os: Vec<String>,
}

/// How a `hook` pack (a mod loader or launcher) starts the game: `exe` is a placed file of the pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Launch {
    pub exe: String,
    #[serde(default)]
    pub args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackManifest {
    pub ident: String,
    pub title: String,
    pub rev: String,
    pub blurb: String,
    pub credits: Vec<Credit>,
    pub licence: String,
    pub class: PackClass,
    #[serde(default)]
    pub topics: Vec<String>,
    pub target: Target,
    #[serde(default)]
    pub needs: Vec<Need>,
    #[serde(default)]
    pub clashes: Vec<String>,
    #[serde(default)]
    pub place: Vec<Place>,
    #[serde(default)]
    pub entry: Vec<Entry>,
    #[serde(default)]
    pub tunables: Vec<Tunable>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch: Option<Launch>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires: Option<Requires>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PackIssue {
    pub code: &'static str,
    pub path: String,
    pub message: String,
}

fn issue(code: &'static str, path: impl Into<String>, message: impl Into<String>) -> PackIssue {
    PackIssue { code, path: path.into(), message: message.into() }
}

static IDENT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9-]{1,38}/[a-z0-9][a-z0-9-]{1,48}$").expect("static regex"));
static BUILD_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+(\.\d+){1,3}$").expect("static regex"));
static TOPIC_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z0-9-]{2,24}$").expect("static regex"));
static KEY_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z][a-z0-9_]{0,31}$").expect("static regex"));

fn len_ok(s: &str, max: usize) -> bool {
    (1..=max).contains(&s.chars().count())
}

fn dest_ok(d: &str) -> bool {
    d.strip_prefix(DEST_ROOT).is_some_and(is_safe_rel_path)
}

/// Validates an untrusted manifest value; returns every issue found at the first failing stage.
pub fn validate(input: &serde_json::Value) -> Result<PackManifest, Vec<PackIssue>> {
    let m: PackManifest = serde_json::from_value(input.clone()).map_err(|e| vec![issue("schema", "", e.to_string())])?;
    let schema = schema_issues(&m);
    if !schema.is_empty() {
        return Err(schema);
    }
    let semantic = semantic_issues(&m);
    if semantic.is_empty() { Ok(m) } else { Err(semantic) }
}

fn schema_issues(m: &PackManifest) -> Vec<PackIssue> {
    let mut out = Vec::new();
    let mut bad = |path: String, msg: &str| out.push(issue("schema", path, msg));
    if !IDENT_RE.is_match(&m.ident) {
        bad("ident".into(), "invalid ident");
    }
    if !len_ok(&m.title, 60) {
        bad("title".into(), "title must be 1-60 characters");
    }
    if semver::Version::parse(&m.rev).is_err() {
        bad("rev".into(), "must be semver");
    }
    if !len_ok(&m.blurb, 160) {
        bad("blurb".into(), "blurb must be 1-160 characters");
    }
    if m.credits.is_empty() {
        bad("credits".into(), "at least one credit is required");
    }
    for (i, c) in m.credits.iter().enumerate() {
        if !len_ok(&c.who, 80) || !len_ok(&c.role, 80) {
            bad(format!("credits.{i}"), "who and role must be 1-80 characters");
        }
        if c.link.as_deref().is_some_and(|l| url::Url::parse(l).is_err()) {
            bad(format!("credits.{i}.link"), "must be a URL");
        }
    }
    if !LICENCES.contains(&m.licence) {
        bad("licence".into(), "must be one of the supported licences (SPDX identifiers)");
    }
    if m.topics.len() > 12 || m.topics.iter().any(|t| !TOPIC_RE.is_match(t)) {
        bad("topics".into(), "up to 12 topics of 2-24 [a-z0-9-]");
    }
    if m.target.game != "gta6" {
        bad("target.game".into(), "game must be gta6");
    }
    if m.target.builds.is_empty() || m.target.builds.iter().any(|b| !BUILD_RE.is_match(b)) {
        bad("target.builds".into(), "at least one build like 1.0.2.1");
    }
    for (i, n) in m.needs.iter().enumerate() {
        if !IDENT_RE.is_match(&n.ident) {
            bad(format!("needs.{i}.ident"), "invalid ident");
        }
        if parse_range(&n.range).is_err() {
            bad(format!("needs.{i}.range"), "must be a semver range");
        }
    }
    if m.clashes.iter().any(|c| !IDENT_RE.is_match(c)) {
        bad("clashes".into(), "invalid ident");
    }
    for (i, p) in m.place.iter().enumerate() {
        if !is_safe_rel_path(&p.src) {
            bad(format!("place.{i}.src"), "must be a safe relative path");
        }
        if p.dest.as_deref().is_some_and(|d| !dest_ok(d)) {
            bad(format!("place.{i}.dest"), "must be null or start with game:/horizon/ and be safe");
        }
    }
    for (i, e) in m.entry.iter().enumerate() {
        if !is_safe_rel_path(&e.file) {
            bad(format!("entry.{i}.file"), "must be a safe relative path");
        }
    }
    if let Some(r) = &m.requires {
        if r.gpu.len() > 2 || r.gpu.iter().any(|g| g != "nvidia" && g != "amd") {
            bad("requires.gpu".into(), "must be nvidia and/or amd");
        }
        if r.os.len() > 3 || r.os.iter().any(|o| o != "windows" && o != "linux" && o != "macos") {
            bad("requires.os".into(), "must be windows, linux and/or macos");
        }
    }
    if let Some(l) = &m.launch {
        if !is_safe_rel_path(&l.exe) {
            bad("launch.exe".into(), "must be a safe relative path");
        }
        if l.args.len() > 16 || l.args.iter().any(|a| !len_ok(a, 200)) {
            bad("launch.args".into(), "at most 16 arguments of 1-200 characters");
        }
    }
    for (i, t) in m.tunables.iter().enumerate() {
        if !KEY_RE.is_match(&t.key) || !len_ok(&t.label, 60) {
            bad(format!("tunables.{i}"), "invalid key or label");
        }
        if let TunableKind::Choice { choices, .. } = &t.kind
            && (choices.len() < 2 || choices.iter().any(String::is_empty))
        {
            bad(format!("tunables.{i}.choices"), "needs at least 2 non-empty choices");
        }
    }
    out
}

fn semantic_issues(m: &PackManifest) -> Vec<PackIssue> {
    let mut out = Vec::new();
    let blurb = m.blurb.to_lowercase();
    if !(m.credits.iter().any(|c| blurb.contains(&c.who.to_lowercase())) || blurb.contains(FIRST_PARTY)) {
        out.push(issue("blurb_credit", "blurb", "blurb must name an author from credits (or say 'By HorizonMods')"));
    }
    if m.needs.iter().any(|n| n.ident == m.ident) {
        out.push(issue("self_need", "needs", "a pack cannot need itself"));
    }
    if m.clashes.contains(&m.ident) {
        out.push(issue("self_clash", "clashes", "a pack cannot clash with itself"));
    }
    let needed: BTreeSet<&str> = m.needs.iter().map(|n| n.ident.as_str()).collect();
    for c in m.clashes.iter().filter(|c| needed.contains(c.as_str())) {
        out.push(issue("need_clash", "clashes", format!("{c} is both needed and a clash")));
    }
    if m.place.iter().map(|p| &p.src).collect::<BTreeSet<_>>().len() != m.place.len() {
        out.push(issue("dup_src", "place", "duplicate place.src"));
    }
    for (i, e) in m.entry.iter().enumerate() {
        let covered = m.place.iter().any(|p| {
            p.dest.is_some() && (e.file == p.src || e.file.starts_with(&format!("{}/", p.src.trim_end_matches('/'))))
        });
        if !covered {
            out.push(issue("entry_unplaced", format!("entry.{i}.file"), format!("{} is not installed by any place rule", e.file)));
        }
    }
    for (i, t) in m.tunables.iter().enumerate() {
        let bad = match &t.kind {
            TunableKind::Choice { choices, default } => !choices.contains(default),
            TunableKind::Number { default, min, max } => min > max || default < min || default > max,
            TunableKind::Toggle { .. } => false,
        };
        if bad {
            out.push(issue("bad_default", format!("tunables.{i}.default"), "default must be a valid choice / lie within min..max"));
        }
    }
    if m.tunables.iter().map(|t| &t.key).collect::<BTreeSet<_>>().len() != m.tunables.len() {
        out.push(issue("dup_tunable", "tunables", "duplicate tunable key"));
    }
    if let Some(r) = &m.requires
        && (r.gpu.iter().collect::<BTreeSet<_>>().len() != r.gpu.len() || r.os.iter().collect::<BTreeSet<_>>().len() != r.os.len())
    {
        out.push(issue("requires_dup", "requires", "gpu and os values must not repeat"));
    }
    if let Some(l) = &m.launch {
        if m.class != PackClass::Hook {
            out.push(issue("launch_class", "launch", "only a hook pack can declare launch"));
        }
        if !m.place.iter().any(|p| p.dest.is_some() && p.src == l.exe) {
            out.push(issue("launch_unplaced", "launch.exe", format!("{} must be a file listed in place with a game destination", l.exe)));
        }
    }
    if m.class == PackClass::Plugin && m.entry.is_empty() {
        out.push(issue("plugin_entry", "entry", "a plugin pack needs at least one entry"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn base() -> Value {
        json!({"ident":"aa/bb","title":"T","rev":"1.0.0","blurb":"Made by Ann","credits":[{"who":"Ann","role":"author"}],
               "licence":"MIT","class":"asset","target":{"game":"gta6","builds":["1.0"]}})
    }
    fn codes(v: &Value) -> Vec<&'static str> {
        validate(v).err().unwrap_or_default().iter().map(|i| i.code).collect()
    }

    #[test]
    fn base_is_valid() {
        assert!(validate(&base()).is_ok());
    }

    #[test]
    fn semantic_codes() {
        let mut v = base();
        v["clashes"] = json!(["aa/bb", "cc/dd"]);
        v["needs"] = json!([{"ident":"cc/dd","range":"*"}]);
        assert_eq!(codes(&v), ["self_clash", "need_clash"]);
        let mut v = base();
        v["place"] = json!([{"src":"x/","dest":null},{"src":"x/","dest":null}]);
        v["entry"] = json!([{"file":"x/a.dll","kind":"script"}]);
        assert_eq!(codes(&v), ["dup_src", "entry_unplaced"]);
        let mut v = base();
        v["tunables"] = json!([
            {"key":"k","label":"L","kind":"choice","choices":["a","b"],"default":"c"},
            {"key":"k","label":"L","kind":"number","default":11,"min":1,"max":10}]);
        assert_eq!(codes(&v), ["bad_default", "bad_default", "dup_tunable"]);
    }

    #[test]
    fn schema_stage_wins_and_unknown_field_rejected() {
        let mut v = base();
        v["extra"] = json!(1);
        assert_eq!(codes(&v), ["schema"]);
        let mut v = base();
        v["class"] = json!("plugin"); // would also be plugin_entry, but schema errors come first
        v["rev"] = json!("nope");
        assert_eq!(codes(&v), ["schema"]);
    }

    #[test]
    fn dest_rules() {
        assert!(dest_ok("game:/horizon/a/"));
        assert!(!dest_ok("game:/horizon/"));
        assert!(!dest_ok("game:/horizon/../x"));
        assert!(!dest_ok("C:/Windows/"));
    }
}
