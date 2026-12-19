//! Test helpers shared by the core crates. Not for production code.
use hz_kernel::Clock;
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};

/// Scratch layout: `game/` (the fake game folder), `state/` (ledger + lock), `staging/`.
pub struct TempGame {
    _dir: tempfile::TempDir,
    pub root: PathBuf,
    pub state: PathBuf,
    pub staging: PathBuf,
}

impl Default for TempGame {
    fn default() -> Self {
        Self::new()
    }
}

impl TempGame {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let base = dir.path().to_path_buf();
        let (root, state, staging) = (base.join("game"), base.join("state"), base.join("staging"));
        for d in [&root, &state, &staging] {
            fs::create_dir_all(d).expect("mkdir");
        }
        Self { _dir: dir, root, state, staging }
    }

    pub fn write(&self, rel: &str, bytes: &[u8]) {
        write_file(&self.root.join(rel), bytes);
    }

    pub fn read(&self, rel: &str) -> Option<Vec<u8>> {
        fs::read(self.root.join(rel)).ok()
    }

    /// Every file under the game root (relative path -> bytes) plus every directory (value `None`),
    /// so "byte-exact stock" also covers leftover empty directories.
    pub fn snapshot(&self) -> BTreeMap<String, Option<Vec<u8>>> {
        let mut out = BTreeMap::new();
        walk(&self.root, &self.root, &mut out);
        out
    }
}

fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<String, Option<Vec<u8>>>) {
    for e in fs::read_dir(dir).expect("read_dir") {
        let p = e.expect("entry").path();
        let rel = p.strip_prefix(root).expect("prefix").to_string_lossy().replace('\\', "/");
        if p.is_dir() {
            out.insert(format!("{rel}/"), None);
            walk(root, &p, out);
        } else {
            out.insert(rel, Some(fs::read(&p).expect("read")));
        }
    }
}

pub fn write_file(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(path, bytes).expect("write");
}

pub struct FakeClock(AtomicI64);

impl FakeClock {
    pub fn new(start: i64) -> Self {
        Self(AtomicI64::new(start))
    }
    pub fn advance(&self, secs: i64) {
        self.0.fetch_add(secs, Ordering::SeqCst);
    }
}

impl Clock for FakeClock {
    fn now_unix(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

/// Builds a pack as a folder or as a `.hzpack` zip.
pub struct PackFolder {
    ident: String,
    rev: String,
    files: Vec<(String, Vec<u8>)>,
    place: Vec<(String, Option<String>)>,
    needs: Vec<(String, String)>,
    launch: Option<(String, Vec<String>)>,
    plugins: Vec<String>,
    /// Extra top-level manifest fields (e.g. schema 2's `schema`, `licence`, `features`), set last.
    extra: Vec<(String, serde_json::Value)>,
}

impl PackFolder {
    pub fn new(ident: &str, rev: &str) -> Self {
        Self { ident: ident.into(), rev: rev.into(), files: vec![], place: vec![], needs: vec![], launch: None, plugins: vec![], extra: vec![] }
    }
    /// Sets a top-level manifest field, overriding the default.
    pub fn field(mut self, key: &str, value: serde_json::Value) -> Self {
        self.extra.push((key.into(), value));
        self
    }
    pub fn file(mut self, path: &str, bytes: &[u8]) -> Self {
        self.files.push((path.into(), bytes.to_vec()));
        self
    }
    /// `dest` is the manifest value, e.g. `game:/horizon/a.dll`; `None` keeps the file inside the pack.
    pub fn place(mut self, src: &str, dest: Option<&str>) -> Self {
        self.place.push((src.into(), dest.map(Into::into)));
        self
    }
    /// Makes this a mod loader (class `hook`) that starts the game with `exe` (a placed file) and `args`.
    pub fn loader(mut self, exe: &str, args: &[&str]) -> Self {
        self.launch = Some((exe.into(), args.iter().map(|a| (*a).to_owned()).collect()));
        self
    }
    /// Makes this a plugin pack whose entry is `file` (a placed DLL).
    pub fn plugin(mut self, file: &str) -> Self {
        self.plugins.push(file.into());
        self
    }
    pub fn needs(mut self, ident: &str, range: &str) -> Self {
        self.needs.push((ident.into(), range.into()));
        self
    }

    pub fn manifest(&self) -> serde_json::Value {
        let author = self.ident.split('/').next().unwrap_or("author");
        let mut m = serde_json::json!({
            "ident": self.ident, "title": "Test pack", "rev": self.rev,
            "blurb": format!("By {author}"),
            "credits": [{"who": author, "role": "author"}],
            "licence": "MIT", "class": "asset",
            "target": {"game": "horizon", "builds": ["1.0"]},
            "needs": self.needs.iter().map(|(i, r)| serde_json::json!({"ident": i, "range": r})).collect::<Vec<_>>(),
            "place": self.place.iter().map(|(s, d)| serde_json::json!({"src": s, "dest": d})).collect::<Vec<_>>(),
        });
        if !self.plugins.is_empty() {
            m["class"] = "plugin".into();
            m["entry"] = self.plugins.iter().map(|f| serde_json::json!({"file": f, "kind": "pulse"})).collect();
        }
        if let Some((exe, args)) = &self.launch {
            m["class"] = "hook".into();
            m["launch"] = serde_json::json!({"exe": exe, "args": args});
        }
        for (k, v) in &self.extra {
            m[k.as_str()] = v.clone();
        }
        m
    }

    pub fn write_dir(&self, dir: &Path) {
        write_file(&dir.join("pack.json"), self.manifest().to_string().as_bytes());
        for (p, b) in &self.files {
            write_file(&dir.join(p), b);
        }
    }

    pub fn build_hzpack(&self, out: &Path) {
        self.build_zip(out, &[]);
    }

    /// Like `build_hzpack` plus raw entries with arbitrary names, for hostile-archive tests.
    pub fn build_zip(&self, out: &Path, raw: &[(&str, &[u8])]) {
        fs::create_dir_all(out.parent().expect("parent")).expect("mkdir");
        let mut zw = zip::ZipWriter::new(fs::File::create(out).expect("create"));
        let opts = zip::write::SimpleFileOptions::default();
        zw.start_file("pack.json", opts).expect("start");
        zw.write_all(self.manifest().to_string().as_bytes()).expect("write");
        for (p, b) in self.files.iter().map(|(p, b)| (p.as_str(), b.as_slice())).chain(raw.iter().copied()) {
            zw.start_file(p, opts).expect("start");
            zw.write_all(b).expect("write");
        }
        zw.finish().expect("finish");
    }
}
