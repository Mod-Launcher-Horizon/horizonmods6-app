//! A game folder that is a link or a junction, which leads somewhere else by the time the mods come out.
mod support;

use hz_apply::{Deployer, Plan};
use hz_bench::{FakeClock, PackFolder, TempGame};
use hz_kernel::CancelToken;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use support::*;

fn link_dir(link: &Path, target: &Path) {
    #[cfg(windows)]
    let made = std::process::Command::new("cmd").arg("/C").arg("mklink").arg("/J").arg(link).arg(target).output().is_ok_and(|o| o.status.success());
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(target, link).is_ok();
    assert!(made, "no link to a folder can be made in {}", link.display());
}

fn unlink_dir(link: &Path) {
    std::fs::remove_dir(link).or_else(|_| std::fs::remove_file(link)).unwrap();
}

fn read(root: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let (p, name) = (e.path(), e.path().strip_prefix(root).unwrap().display().to_string());
            if p.is_dir() { walk(&p, root, out) } else { out.push((name, std::fs::read(&p).unwrap())) }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

/// Two copies of the game and a junction to the first, in a folder of their own beside the built tests.
fn copies(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    // mklink takes no forward slashes
    let base = Path::new(env!("CARGO_TARGET_TMPDIR")).components().collect::<PathBuf>().join(format!("relinked-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    for copy in ["one", "two"] {
        std::fs::create_dir_all(base.join(copy).join("horizon")).unwrap();
        std::fs::write(base.join(copy).join("horizon/own.bin"), format!("original of {copy}")).unwrap();
    }
    (base.join("one"), base.join("two"), base.join("game"))
}

fn plan(t: &TempGame) -> Plan {
    let one = |ident: &str, file: &str| stage_pack(t, PackFolder::new(ident, "1.0.0").file("f", ident.as_bytes()).place("f", Some(&format!("game:/horizon/{file}"))), file);
    hz_apply::plan(&[one("ann/new", "new.bin"), one("bob/over", "own.bin")]).unwrap()
}

#[test]
fn mods_come_out_of_the_copy_they_were_put_in_when_the_link_leads_to_another_one() {
    for (case, launch) in [("to-the-other", false), ("launch", true), ("nowhere", false)] {
        let t = TempGame::new();
        let (one, two, link) = copies(case);
        link_dir(&link, &one);
        let (stock_one, stock_two) = (read(&one), read(&two));
        let (plan, d) = (plan(&t), Deployer::new(&link, &t.state, Box::new(Probe(false)), Arc::new(FakeClock::new(1_000))));
        d.apply(&plan, &Quiet, &CancelToken::new()).unwrap();
        assert_ne!(read(&one), stock_one);
        unlink_dir(&link);
        if case != "nowhere" {
            link_dir(&link, &two);
        }

        if launch {
            d.apply(&plan, &Quiet, &CancelToken::new()).unwrap();
            assert_eq!(std::fs::read(two.join("horizon/new.bin")).unwrap(), b"ann/new");
            assert_eq!(read(&one), stock_one, "{case}");
        }
        d.reset_to_stock().unwrap();
        assert_eq!(read(&one), stock_one, "{case}");
        assert_eq!(read(&two), stock_two, "{case}");
        let _ = std::fs::remove_dir_all(one.parent().unwrap());
    }
}

/// The game was moved and the link set to where it is now: the mods came along, also when the old folder was made again since.
#[test]
fn mods_that_came_along_with_a_moved_game_come_out_where_the_link_leads() {
    let t = TempGame::new();
    let (one, two, link) = copies("moved");
    link_dir(&link, &one);
    let stock = read(&one);
    let d = Deployer::new(&link, &t.state, Box::new(Probe(false)), Arc::new(FakeClock::new(1_000)));
    d.apply(&plan(&t), &Quiet, &CancelToken::new()).unwrap();
    unlink_dir(&link);
    std::fs::remove_dir_all(&two).unwrap();
    std::fs::rename(&one, &two).unwrap();
    std::fs::create_dir_all(&one).unwrap();
    link_dir(&link, &two);
    d.reset_to_stock().unwrap();
    assert_eq!(read(&two), stock);
    assert_eq!(read(&one), []);
    unlink_dir(&link);
    let _ = std::fs::remove_dir_all(one.parent().unwrap());
}
