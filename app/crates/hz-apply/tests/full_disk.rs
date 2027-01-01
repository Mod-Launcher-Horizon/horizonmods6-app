//! Reset to stock when the disk with the launcher's own data has no room left. Taking mods out is how people make room.
mod support;

use hz_apply::{Deployer, Fs, LedgerState, RealFs};
use hz_bench::{FakeClock, PackFolder, TempGame};
use hz_kernel::CancelToken;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use support::*;

/// A disk without room for a record until something is removed from `data`, and never for a copy. Moving and removing still work.
struct Full {
    data: PathBuf,
    room: AtomicBool,
}

impl Full {
    fn full() -> io::Error {
        io::ErrorKind::StorageFull.into()
    }
}

impl Fs for Full {
    fn create_dir(&self, p: &Path) -> io::Result<()> {
        RealFs.create_dir(p)
    }
    fn remove_dir(&self, p: &Path) -> io::Result<()> {
        RealFs.remove_dir(p)
    }
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        RealFs.rename(from, to)
    }
    fn hard_link(&self, from: &Path, to: &Path) -> io::Result<()> {
        RealFs.hard_link(from, to)
    }
    fn copy(&self, _: &Path, to: &Path) -> io::Result<()> {
        std::fs::write(to, b"")?;
        Err(Self::full())
    }
    fn remove_file(&self, p: &Path) -> io::Result<()> {
        RealFs.remove_file(p)?;
        self.room.fetch_or(p.starts_with(&self.data), SeqCst);
        Ok(())
    }
    fn append_line(&self, ledger: &mut File, line: &str, durable: bool) -> io::Result<()> {
        if self.room.load(SeqCst) { RealFs.append_line(ledger, line, durable) } else { Err(Self::full()) }
    }
}

#[test]
fn a_reset_works_on_a_full_disk_and_loses_no_changed_settings() {
    let t = TempGame::new();
    t.write("horizon/own.bin", b"original");
    let stock = t.snapshot();
    let pack = PackFolder::new("ann/one", "1.0.0").file("f", b"mod").file("s", b"fov=1").place("f", Some("game:/horizon/own.bin")).place("s", Some("game:/horizon/one/set.ini"));
    let plan = hz_apply::plan(&[stage_pack(&t, pack, "one")]).unwrap();
    let clock = Arc::new(FakeClock::new(1_000));
    let d = Deployer::new(&t.root, &t.state, Box::new(Probe(false)), clock.clone());
    for _ in 0..2 {
        d.apply(&plan, &Quiet, &CancelToken::new()).unwrap();
        d.reset_to_stock().unwrap();
        clock.advance(10);
    }
    d.apply(&plan, &Quiet, &CancelToken::new()).unwrap();
    t.write("horizon/one/set.ini", b"fov=100, set by the player");

    let disk = Full { data: t.state.clone(), room: false.into() };
    let undone = hz_apply::reset_to_stock(&t.state, &Probe(false), &disk, clock.as_ref()).unwrap();
    assert_eq!(d.state().unwrap(), LedgerState::Stock);
    assert_eq!(t.read("horizon/own.bin").unwrap(), b"original");
    let [kept] = &undone.kept[..] else { panic!("{:?}", undone.kept) };
    let moved = kept.moved_to.clone().unwrap();
    assert!(!kept.again && moved.starts_with(&t.root), "{moved:?}");
    assert_eq!(std::fs::read(&moved).unwrap(), b"fov=100, set by the player");
    std::fs::remove_dir_all(t.root.join(".hz-kept")).unwrap();
    assert_eq!(t.snapshot(), stock);
}
