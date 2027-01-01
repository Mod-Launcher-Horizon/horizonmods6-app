//! A path the server would refuse is refused before anything is unpacked.
use hz_apply::{ApplyError, stage};
use hz_bench::{PackFolder, TempGame};

/// Folders are gone through one inside the other, so a path of thousands of them ended the program.
#[test]
fn a_pack_with_a_path_deeper_than_the_server_takes_is_refused_before_anything_is_unpacked() {
    let t = TempGame::new();
    let pack = |n: usize| {
        let file = format!("{}f", "d/".repeat(n));
        let p = t.state.join(format!("{n}.hzpack"));
        PackFolder::new("ann/deep", "1.0.0").file(&file, b"x").place("d/", Some("game:/horizon/x/")).build_hzpack(&p);
        p
    };
    for n in [65, 5000] {
        let e = stage(&pack(n), &t.staging, None).unwrap_err();
        assert!(matches!(&e, ApplyError::Invalid(m) if m.contains("more than 64 folders deep") && m.len() < 250), "{e}");
    }
    assert!(std::fs::read_dir(&t.staging).unwrap().next().is_none());
    stage(&pack(64), &t.staging, None).unwrap();
}
