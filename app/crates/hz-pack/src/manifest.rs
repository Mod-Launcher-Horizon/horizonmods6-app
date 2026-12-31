//! `pack.json` types and validation; the rules mirror contracts/src/pack.ts and share its issue codes.
use crate::safe_path::is_safe_rel_path;
use crate::spdx::{self, SpdxExpr};
use hz_kernel::graph::parse_range;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::LazyLock;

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
    /// An ASI plugin (schema 2).
    Asi,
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
    /// Short lower-case names of the game ports the pack works with (larp, pengvin, ...). Empty means any.
    #[serde(default)]
    pub ports: Vec<String>,
}

/// How a `hook` pack (a mod loader or launcher) starts the game: `exe` is a placed file of the pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Launch {
    pub exe: String,
    #[serde(default)]
    pub args: Vec<String>,
}

/// One built file and its hash (schema 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildOutput {
    pub file: String,
    pub sha256: String,
}

/// How the shipped binaries were built from the source commit (schema 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Build {
    pub toolchain: String,
    pub command: String,
    pub reproducible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attestation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow: Option<String>,
    pub outputs: Vec<BuildOutput>,
}

/// Where the source of a code-bearing pack lives (schema 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub repo: String,
    pub commit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<Build>,
}

/// Someone else's work in the pack (schema 2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reuse {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ident: Option<String>,
    pub url: String,
    pub author: String,
    pub licence: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission: Option<String>,
}

/// What the pack does, shown to players (schema 2).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Features {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub menu: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spawns: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub player_state: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub economy: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackManifest {
    /// 2 for schema 2 packs; absent for schema 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<u8>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
    #[serde(default, rename = "licenceFile", skip_serializing_if = "Option::is_none")]
    pub licence_file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reuses: Option<Vec<Reuse>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub features: Option<Features>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provides: Option<Vec<String>>,
    #[serde(default, rename = "externalNeeds", skip_serializing_if = "Option::is_none")]
    pub external_needs: Option<Vec<ExternalNeed>>,
}

/// Something the mod needs that HorizonMods does not offer: the player fetches it from `url`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExternalNeed {
    pub name: String,
    pub url: String,
    #[serde(default, deserialize_with = "not_null", skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, deserialize_with = "not_null", skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PackIssue {
    pub code: &'static str,
    pub path: String,
    pub message: String,
    /// A review note passes validation and is shown to moderators; everything else is an error.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub review: bool,
}

fn issue(code: &'static str, path: impl Into<String>, message: impl Into<String>) -> PackIssue {
    PackIssue { code, path: path.into(), message: message.into(), review: false }
}

fn note(code: &'static str, path: impl Into<String>, message: impl Into<String>) -> PackIssue {
    PackIssue { review: true, ..issue(code, path, message) }
}

static IDENT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9-]{1,38}/[a-z0-9][a-z0-9-]{1,48}$").expect("static regex"));
/// A port's short name: 2-30 characters, lower-case letters, digits and dashes, not starting with a dash.
fn port_name_ok(s: &str) -> bool {
    (2..=30).contains(&s.len()) && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') && !s.starts_with('-')
}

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
    validate_full(input).map(|(m, _)| m)
}

/// Like `validate`, and also returns the review notes (issues that pass, for moderators).
pub fn validate_full(input: &serde_json::Value) -> Result<(PackManifest, Vec<PackIssue>), Vec<PackIssue>> {
    let m: PackManifest = serde_json::from_value(input.clone()).map_err(|e| vec![issue("schema", "", e.to_string())])?;
    let schema = schema_issues(&m);
    if !schema.is_empty() {
        return Err(schema);
    }
    let mut all = semantic_issues(&m);
    if m.schema == Some(2) {
        all.extend(v2_issues(&m));
    } else {
        for (field, used) in [
            ("source", m.source.is_some()),
            ("licenceFile", m.licence_file.is_some()),
            ("reuses", m.reuses.is_some()),
            ("permissions", m.permissions.is_some()),
            ("features", m.features.is_some()),
            ("provides", m.provides.is_some()),
            ("externalNeeds", m.external_needs.is_some()),
        ] {
            if used {
                all.push(issue("needs_schema_2", field, format!("{field} needs \"schema\": 2")));
            }
        }
        for (i, e) in m.entry.iter().enumerate() {
            if e.kind == EntryKind::Asi {
                all.push(issue("needs_schema_2", format!("entry.{i}.kind"), "asi entries need \"schema\": 2"));
            }
        }
    }
    let (notes, errors): (Vec<_>, Vec<_>) = all.into_iter().partition(|i| i.review);
    if errors.is_empty() { Ok((m, notes)) } else { Err(errors.into_iter().chain(notes).collect()) }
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
    if !len_ok(&m.licence, 60) {
        bad("licence".into(), "licence must be 1-60 characters");
    }
    if m.topics.len() > 12 || m.topics.iter().any(|t| !TOPIC_RE.is_match(t)) {
        bad("topics".into(), "up to 12 topics of 2-24 [a-z0-9-]");
    }
    if m.target.game != "horizon" {
        bad("target.game".into(), "game must be horizon");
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
        if r.ports.len() > 8 || r.ports.iter().any(|p| !port_name_ok(p)) {
            bad("requires.ports".into(), "at most 8 port names, lower case letters, digits and dashes (like larp)");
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
    if m.schema.is_some_and(|v| v != 2) {
        bad("schema".into(), "schema must be 2 (or absent)");
    }
    if let Some(src) = &m.source {
        if !source_repo_ok(&src.repo) {
            bad("source.repo".into(), "must be an https address on github.com, gitlab.com or codeberg.org, or a rad: id");
        }
        if !COMMIT_RE.is_match(&src.commit) {
            bad("source.commit".into(), "must be a full 40-character commit sha, not a branch");
        }
        if src.tag.as_deref().is_some_and(|t| !len_ok(t, 100)) {
            bad("source.tag".into(), "tag must be 1-100 characters");
        }
        if src.path.as_deref().is_some_and(|p| !is_safe_rel_path(p)) {
            bad("source.path".into(), "must be a safe relative path");
        }
        if let Some(b) = &src.build {
            if !len_ok(&b.toolchain, 120) || !len_ok(&b.command, 500) {
                bad("source.build".into(), "toolchain (1-120) and command (1-500 characters) are required");
            }
            if b.attestation.as_deref().is_some_and(|a| a != "github" && a != "slsa") {
                bad("source.build.attestation".into(), "must be github or slsa");
            }
            if b.workflow.as_deref().is_some_and(|w| !is_safe_rel_path(w)) {
                bad("source.build.workflow".into(), "must be a safe relative path");
            }
            if b.outputs.is_empty() || b.outputs.len() > 200 || b.outputs.iter().any(|o| !is_safe_rel_path(&o.file) || !SHA256_RE.is_match(&o.sha256)) {
                bad("source.build.outputs".into(), "1-200 outputs, each a safe path and a sha256");
            }
        }
    }
    if m.licence_file.as_deref().is_some_and(|f| !is_safe_rel_path(f)) {
        bad("licenceFile".into(), "must be a safe relative path");
    }
    if let Some(reuses) = &m.reuses {
        if reuses.len() > 100 {
            bad("reuses".into(), "at most 100 reuses");
        }
        for (i, r) in reuses.iter().enumerate() {
            let fields_ok = len_ok(&r.name, 80) && len_ok(&r.author, 80) && len_ok(&r.licence, 120) && url::Url::parse(&r.url).is_ok()
                && r.ident.as_deref().is_none_or(|x| IDENT_RE.is_match(x))
                && r.permission.as_deref().is_none_or(|p| url::Url::parse(p).is_ok())
                && r.files.as_ref().is_none_or(|f| f.len() <= 500 && f.iter().all(|p| is_safe_rel_path(p)));
            if !fields_ok {
                bad(format!("reuses.{i}"), "name and author 1-80, licence 1-120 characters, url and permission URLs, safe file paths");
            }
        }
    }
    if let Some(p) = &m.permissions
        && (p.len() > 5 || p.iter().any(|x| !PERMISSIONS.contains(&x.as_str())))
    {
        bad("permissions".into(), "hook, memory.read, memory.write, frame and/or menu");
    }
    if let Some(p) = &m.provides
        && (p.len() > 2 || p.iter().any(|x| x != "pulse-1" && x != "asi-loader"))
    {
        bad("provides".into(), "pulse-1 and/or asi-loader");
    }
    if let Some(list) = &m.external_needs {
        let plain = |s: &str, max: usize| !s.is_empty() && s.chars().count() <= max && PLAIN_RE.is_match(s) && SEEN_RE.is_match(s);
        if list.len() > 8 {
            bad("externalNeeds".into(), "at most 8");
        }
        for (i, n) in list.iter().enumerate() {
            let ok = plain(&n.name, 60) && n.url.len() <= 200 && EXTERNAL_URL_RE.is_match(&n.url) && !DOT_SEGMENT_RE.is_match(&n.url) && n.version.as_deref().is_none_or(|v| plain(v, 30)) && n.note.as_deref().is_none_or(|v| plain(v, 200));
            if !ok {
                bad(format!("externalNeeds.{i}"), "a name of one line, an https link to GitHub, GitLab, Codeberg, Radicle or git.gtahub.st, and optionally a version and a note");
            }
        }
    }
    out
}

const PERMISSIONS: [&str; 5] = ["hook", "memory.read", "memory.write", "frame", "menu"];
/// The hosts and characters of contracts/src/pack.ts EXTERNAL_URL_RE.
static EXTERNAL_URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https://(github\.com|gitlab\.com|codeberg\.org|app\.radicle\.xyz|radicle\.network|git\.gtahub\.st)/[A-Za-z0-9._~%!$&'()*+,;=:@/?#-]+$").expect("static regex")
});
/// One line of plain text, as PLAIN_RE there.
static PLAIN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[^\x00-\x1f\x7f-\x9f\x{ad}\x{61c}\x{115f}\x{1160}\x{200b}-\x{200f}\x{2028}-\x{202e}\x{2060}-\x{2069}\x{3164}\x{feff}\x{ffa0}\x{e0000}-\x{e007f}]+$").expect("static regex")
});
static SEEN_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{N}]").expect("static regex"));
/// DOT_SEGMENT_RE there.
static DOT_SEGMENT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)/(\.|%2e){1,2}([/?#]|$)").expect("static regex"));

/// An optional text that may be left out but not written as `null`, which the server's rules refuse.
fn not_null<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}
static COMMIT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{40}$").expect("static regex"));
static SHA256_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{64}$").expect("static regex"));
static RAD_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^rad:z[1-9A-HJ-NP-Za-km-z]{20,60}$").expect("static regex"));

fn source_repo_ok(repo: &str) -> bool {
    if RAD_RE.is_match(repo) {
        return true;
    }
    url::Url::parse(repo).is_ok_and(|u| {
        u.scheme() == "https"
            && matches!(u.host_str(), Some("github.com" | "gitlab.com" | "codeberg.org"))
            && u.path_segments().is_some_and(|s| s.filter(|x| !x.is_empty()).count() >= 2)
            && u.query().is_none()
            && u.fragment().is_none()
    })
}

fn semantic_issues(m: &PackManifest) -> Vec<PackIssue> {
    let mut out = Vec::new();
    let blurb = m.blurb.to_lowercase();
    // Schema 2 matches whole words ("Ann" does not match "Annual"); schema 1 keeps its substring match so existing packs stay valid.
    let has = |name: &str| if m.schema == Some(2) { mentions(&blurb, &name.to_lowercase()) } else { blurb.contains(&name.to_lowercase()) };
    if !(m.credits.iter().any(|c| has(&c.who)) || has(FIRST_PARTY)) {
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
        && (r.gpu.iter().collect::<BTreeSet<_>>().len() != r.gpu.len()
            || r.os.iter().collect::<BTreeSet<_>>().len() != r.os.len()
            || r.ports.iter().collect::<BTreeSet<_>>().len() != r.ports.len())
    {
        out.push(issue("requires_dup", "requires", "gpu, os and ports values must not repeat"));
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

/// `name` appears in `text` as a whole word or phrase (both lowercase): not inside a longer word.
fn mentions(text: &str, name: &str) -> bool {
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    text.match_indices(name).any(|(at, _)| !word(text[..at].chars().next_back()) && !word(text[at + name.len()..].chars().next()))
}

/// Which pack licences may include a copyleft work; any other pair is a review note. Same table as contracts/src/pack.ts.
const COPYLEFT_OK: [(&str, &[&str]); 8] = [
    ("GPL-2.0-only", &["GPL-2.0-only"]),
    ("GPL-2.0-or-later", &["GPL-2.0-only", "GPL-2.0-or-later", "GPL-3.0-only", "GPL-3.0-or-later", "AGPL-3.0-only", "AGPL-3.0-or-later"]),
    ("GPL-3.0-only", &["GPL-3.0-only", "AGPL-3.0-only"]),
    ("GPL-3.0-or-later", &["GPL-3.0-only", "GPL-3.0-or-later", "AGPL-3.0-only", "AGPL-3.0-or-later"]),
    ("AGPL-3.0-only", &["AGPL-3.0-only"]),
    ("AGPL-3.0-or-later", &["AGPL-3.0-only", "AGPL-3.0-or-later"]),
    ("CC-BY-SA-3.0", &["CC-BY-SA-3.0", "CC-BY-SA-4.0"]),
    ("CC-BY-SA-4.0", &["CC-BY-SA-4.0", "GPL-3.0-only", "GPL-3.0-or-later"]),
];

fn is_copyleft(id: &str) -> bool {
    ["GPL-", "AGPL-", "LGPL-", "CC-BY-SA-", "CC-BY-NC-SA-"].iter().any(|p| id.starts_with(p))
}

/// The schema 2 rules; codes and order match v2Issues in contracts/src/pack.ts.
fn v2_issues(m: &PackManifest) -> Vec<PackIssue> {
    let mut out = Vec::new();
    let lic: Option<SpdxExpr> = match spdx::parse(&m.licence) {
        Ok(e) => Some(e),
        Err(e) => {
            out.push(issue("licence_spdx", "licence", format!("not a valid SPDX licence expression: {e}")));
            None
        }
    };
    let code = !m.entry.is_empty() || matches!(m.class, PackClass::Plugin | PackClass::Hook) || m.launch.is_some();
    if let Some(e) = &lic
        && spdx::ids(e).iter().any(|id| id.starts_with("LicenseRef-"))
        && m.licence_file.is_none()
    {
        out.push(issue("licence_file", "licenceFile", "a LicenseRef licence needs licenceFile, the file in the pack with its text"));
    }

    let build = m.source.as_ref().and_then(|s| s.build.as_ref());
    if code && m.source.is_none() {
        out.push(note("closed_source", "source", "the code has no public source: nobody can read what it does, so test it with extra care"));
    }
    if !m.entry.is_empty() && m.source.is_some() && build.is_none() {
        out.push(issue("pulse_build", "source.build", "a pack with entries needs source.build: how the binaries were built"));
    }
    if let Some(b) = build {
        if !b.reproducible && b.attestation.is_none() {
            out.push(issue("pulse_provenance", "source.build", "a build that is not reproducible needs an attestation"));
        }
        if b.attestation.is_some() && b.workflow.is_none() {
            out.push(issue("attest_workflow", "source.build.workflow", "an attested build names the workflow that built it"));
        }
    }
    let outputs: BTreeSet<&str> = build.map(|b| b.outputs.iter().map(|o| o.file.as_str()).collect()).unwrap_or_default();
    let entry_files: BTreeSet<&str> = m.entry.iter().map(|e| e.file.as_str()).collect();
    if let Some(b) = build {
        for (i, e) in m.entry.iter().enumerate() {
            if !outputs.contains(e.file.as_str()) {
                out.push(issue("pulse_unlisted", format!("entry.{i}.file"), format!("{} must be listed in source.build.outputs", e.file)));
            }
        }
        for (i, o) in b.outputs.iter().enumerate() {
            if !entry_files.contains(o.file.as_str()) && m.launch.as_ref().is_none_or(|l| l.exe != o.file) {
                out.push(issue("output_unknown", format!("source.build.outputs.{i}.file"), format!("{} is not an entry or the launch program", o.file)));
            }
        }
    }
    if let Some(l) = &m.launch
        && m.source.is_some()
        && !outputs.contains(l.exe.as_str())
    {
        out.push(issue("launch_unlisted", "launch.exe", format!("{} must be listed in source.build.outputs", l.exe)));
    }

    for (i, e) in m.entry.iter().enumerate() {
        let ext = e.file.rsplit_once('.').map(|(_, x)| x.to_ascii_lowercase()).unwrap_or_default();
        match e.kind {
            EntryKind::Script => out.push(issue("entry_script", format!("entry.{i}.kind"), "scripts are not supported; entries are native DLLs (pulse) or ASI plugins (asi)")),
            EntryKind::Pulse if ext != "dll" && ext != "so" => out.push(issue("entry_ext", format!("entry.{i}.file"), "a pulse entry must be a .dll file (.so for a Linux port such as PengVIn)")),
            EntryKind::Asi if ext != "asi" => out.push(issue("entry_ext", format!("entry.{i}.file"), "a asi entry must be a .asi file")),
            _ => {}
        }
    }

    let provides = m.provides.as_deref().unwrap_or_default();
    if !provides.is_empty() && m.class != PackClass::Hook {
        out.push(issue("provides_hook_only", "provides", "only a hook pack can provide a loader contract"));
    }
    if m.class == PackClass::Hook && m.launch.is_none() && provides.is_empty() {
        out.push(issue("provides_hook_only", "launch", "a hook pack must declare launch, provides, or both"));
    }

    let perms = m.permissions.as_deref().unwrap_or_default();
    if m.entry.iter().any(|e| e.kind == EntryKind::Pulse) && perms.is_empty() {
        out.push(issue("perm_missing", "permissions", "a pulse plugin must declare the permissions it uses"));
    }
    let features = m.features.clone().unwrap_or_default();
    if features.menu.unwrap_or(false) != perms.iter().any(|p| p == "menu") {
        out.push(issue("menu_perm", "features.menu", "features.menu and the menu permission must agree"));
    }
    if m.external_needs.as_ref().is_some_and(|n| !n.is_empty()) {
        out.push(note("external_needs", "externalNeeds", "open every link: players are sent there, so it must be what its name says"));
    }
    if features.network.unwrap_or(false) {
        out.push(note("network_declared", "features.network", "the pack opens its own network connections: the release notes must say what it connects to and why"));
    }

    let credited: BTreeSet<&str> = m.credits.iter().map(|c| c.who.as_str()).collect();
    let pack_ids: Option<Vec<&str>> = match &lic {
        Some(SpdxExpr::Licence { id, .. }) => Some(vec![id.as_str()]),
        _ => None, // only a single pack licence is compared
    };
    for (i, r) in m.reuses.as_deref().unwrap_or_default().iter().enumerate() {
        let at = format!("reuses.{i}");
        if !credited.contains(r.author.as_str()) {
            out.push(issue("reuse_uncredited", format!("{at}.author"), format!("{} must also be named in credits", r.author)));
        }
        let rl = match spdx::parse(&r.licence) {
            Ok(e) => e,
            Err(e) => {
                out.push(issue("licence_spdx", format!("{at}.licence"), format!("not a valid SPDX licence expression: {e}")));
                continue;
            }
        };
        let ids = spdx::ids(&rl);
        if ids.iter().any(|id| id.starts_with("LicenseRef-")) && r.permission.is_none() {
            out.push(issue("reuse_no_grant", format!("{at}.permission"), "a reuse under a custom licence needs permission, a link to the author's permission"));
        }
        if ids.iter().any(|id| id.contains("-ND-") || id.ends_with("-ND")) && r.modified.unwrap_or(true) && r.permission.is_none() {
            out.push(issue("reuse_nd", format!("{at}.modified"), "a no-derivatives work cannot be modified without the author's permission"));
        }
        if ids.iter().any(|id| id.contains("-NC-") || id.ends_with("-NC")) {
            out.push(note("reuse_nc", format!("{at}.licence"), "a non-commercial licence: check the pack is not sold or monetised"));
        }
        for id in ids.iter().copied().filter(|id| is_copyleft(id)) {
            let allowed = COPYLEFT_OK.iter().find(|(k, _)| *k == id).map(|(_, v)| *v);
            match (allowed, &pack_ids) {
                (Some(allowed), Some(pack)) => {
                    if !pack.iter().all(|p| allowed.contains(p)) {
                        out.push(issue("copyleft_conflict", format!("{at}.licence"), format!("{id} work can only be included in a pack under {}", allowed.join(", "))));
                    }
                }
                _ => out.push(note("copyleft_unknown", format!("{at}.licence"), format!("check that {id} allows the pack's licence {}", m.licence))),
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn base() -> Value {
        json!({"ident":"aa/bb","title":"T","rev":"1.0.0","blurb":"Made by Ann","credits":[{"who":"Ann","role":"author"}],
               "licence":"MIT","class":"asset","target":{"game":"horizon","builds":["1.0"]}})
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

#[cfg(test)]
mod external_need_tests {
    use super::{DOT_SEGMENT_RE, PLAIN_RE, SEEN_RE};

    #[test]
    fn folding_paths_and_unseen_names_are_refused() {
        for bad in ["https://github.com/a/../b", "https://github.com/a/%2E%2e/b", "https://github.com/a/."] {
            assert!(DOT_SEGMENT_RE.is_match(bad), "{bad}");
        }
        assert!(!DOT_SEGMENT_RE.is_match("https://github.com/a/b/.github/x..y"));
        for bad in ["\u{3164}", "VI\u{61c}SE", "VISE\u{e0041}"] {
            assert!(!PLAIN_RE.is_match(bad), "{bad:?}");
        }
        assert!(!SEEN_RE.is_match("   "));
    }
}

#[cfg(test)]
mod starter_tests {
    #[test]
    fn the_starter_mod_is_valid() {
        let text = include_str!("../../../../docs/starter-mod/pack.json");
        // a pack with no rule builds, and installs nothing
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../docs/starter-mod/");
        let rules = serde_json::from_str::<serde_json::Value>(text).unwrap()["place"].as_array().cloned().unwrap_or_default();
        assert!(!rules.is_empty() && rules.iter().all(|r| std::path::Path::new(folder).join(r["src"].as_str().unwrap()).exists()));
        assert_eq!(super::validate(&serde_json::from_str(text).unwrap()).err().unwrap_or_default().iter().map(|i| i.message.clone()).collect::<Vec<_>>(), Vec::<String>::new());
    }
}
