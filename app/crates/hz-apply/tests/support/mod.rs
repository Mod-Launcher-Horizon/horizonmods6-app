#![allow(dead_code)] // each test binary uses a different subset
use hz_apply::*;
use hz_bench::{FakeClock, PackFolder, TempGame};
use hz_kernel::{CancelToken, EventSink, Progress};
use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

pub struct Quiet;
impl EventSink for Quiet {
    fn progress(&self, _: &str, _: Progress) {}
    fn log(&self, _: &str) {}
}

pub struct Probe(pub bool);
impl RunningProbe for Probe {
    fn is_running(&self) -> bool {
        self.0
    }
}

/// Filesystem that can fail at the Nth mutation. `sticky` makes every later mutation fail too,
/// which is what a process crash looks like from the disk's point of view.
pub struct FlakyFs {
    pub ops: Arc<AtomicUsize>,
    pub fail_at: Option<usize>,
    pub sticky: bool,
    pub no_link: bool,
    dead: AtomicBool,
}

impl FlakyFs {
    pub fn new(fail_at: Option<usize>, sticky: bool, no_link: bool) -> Self {
        Self { ops: Arc::new(AtomicUsize::new(0)), fail_at, sticky, no_link, dead: AtomicBool::new(false) }
    }

    fn gate(&self) -> io::Result<bool> {
        let n = self.ops.fetch_add(1, Ordering::SeqCst);
        if self.dead.load(Ordering::SeqCst) {
            return Err(io::Error::other("crashed earlier"));
        }
        if self.fail_at == Some(n) {
            if self.sticky {
                self.dead.store(true, Ordering::SeqCst);
            }
            return Ok(false);
        }
        Ok(true)
    }

    fn run(&self, f: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        if self.gate()? { f() } else { Err(io::Error::other("injected failure")) }
    }
}

impl Fs for FlakyFs {
    fn create_dir(&self, p: &Path) -> io::Result<()> {
        self.run(|| RealFs.create_dir(p))
    }
    fn remove_dir(&self, p: &Path) -> io::Result<()> {
        self.run(|| RealFs.remove_dir(p))
    }
    fn rename(&self, a: &Path, b: &Path) -> io::Result<()> {
        self.run(|| RealFs.rename(a, b))
    }
    fn hard_link(&self, a: &Path, b: &Path) -> io::Result<()> {
        if self.no_link {
            return Err(io::Error::other("cross-device link"));
        }
        self.run(|| RealFs.hard_link(a, b))
    }
    fn copy(&self, a: &Path, b: &Path) -> io::Result<()> {
        if self.gate()? {
            return RealFs.copy(a, b);
        }
        // Die halfway through the data, leaving a torn file behind.
        let data = std::fs::read(a)?;
        std::fs::write(b, &data[..data.len() / 2])?;
        Err(io::Error::other("injected failure"))
    }
    fn remove_file(&self, p: &Path) -> io::Result<()> {
        self.run(|| RealFs.remove_file(p))
    }
    fn append_line(&self, ledger: &mut std::fs::File, line: &str, durable: bool) -> io::Result<()> {
        if self.gate()? {
            return RealFs.append_line(ledger, line, durable);
        }
        // Die halfway through the line.
        io::Write::write_all(ledger, &line.as_bytes()[..line.len() / 2])?;
        Err(io::Error::other("injected failure"))
    }
}

pub type Snapshot = BTreeMap<String, Option<Vec<u8>>>;

pub struct Fix {
    pub t: TempGame,
    pub plan: Plan,
    pub stock: Snapshot,
}

pub fn stage_pack(t: &TempGame, p: PackFolder, name: &str) -> PlanMod {
    let file = t.staging.join(format!("in/{name}.hzpack"));
    p.build_hzpack(&file);
    stage(&file, &t.staging.join("store"), None).unwrap().to_plan_mod()
}

/// A game with originals that mods will overwrite, and two conflicting mods.
pub fn fixture() -> Fix {
    let t = TempGame::new();
    t.write("game.exe", b"EXE");
    t.write("horizon/lib/a.dll", b"ORIGINAL-A");
    t.write("horizon/cfg/keep.ini", b"KEEP");
    let a = stage_pack(
        &t,
        PackFolder::new("alice/mod-a", "1.0.0")
            .file("bin/a.dll", b"A-DLL")
            .file("same.cfg", b"A-CFG")
            .file("x/y.dat", b"DEEP")
            .place("bin/", Some("game:/horizon/lib/"))
            .place("same.cfg", Some("game:/horizon/cfg/same.cfg"))
            .place("x/", Some("game:/horizon/new/deep/")),
        "a",
    );
    let b = stage_pack(&t, PackFolder::new("bob/mod-b", "2.0.0").file("same.cfg", b"B-CFG").place("same.cfg", Some("game:/horizon/cfg/same.cfg")), "b");
    let plan = plan(&[a, b]).unwrap();
    let stock = t.snapshot();
    Fix { t, plan, stock }
}

pub fn deployer(f: &Fix, fs: Option<FlakyFs>) -> Deployer {
    let d = Deployer::new(&f.t.root, &f.t.state, Box::new(Probe(false)), Arc::new(FakeClock::new(1_000)));
    match fs {
        Some(fs) => d.with_fs(Box::new(fs)),
        None => d,
    }
}

pub fn apply(d: &Deployer, f: &Fix) -> hz_apply::Result<ApplyReport> {
    d.apply(&f.plan, &Quiet, &CancelToken::new())
}
