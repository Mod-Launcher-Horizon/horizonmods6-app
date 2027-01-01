//! The builder makes no pack with a path the server refuses.
use hz_kernel::ErrorCode;
use hz_pack::{build_pack, build_pack_excluding};
use std::fs;

const MANIFEST: &str = r#"{"ident":"aa/bb","title":"T","rev":"1.0.0","blurb":"By HorizonMods","credits":[{"who":"X","role":"r"}],
    "licence":"MIT","class":"asset","target":{"game":"horizon","builds":["1.0"]},"place":[{"src":"d/","dest":"game:/horizon/d/"}]}"#;

#[test]
fn a_path_the_server_would_refuse_is_refused_here() {
    let t = tempfile::tempdir().unwrap();
    fs::write(t.path().join("pack.json"), MANIFEST).unwrap();
    let deep = |n: usize| t.path().join("d").join("e/".repeat(n - 1));
    fs::create_dir_all(deep(64)).unwrap();
    fs::write(deep(64).join("f"), "x").unwrap();
    build_pack(t.path()).unwrap();
    fs::create_dir_all(deep(66)).unwrap();
    fs::write(deep(65).join("f"), "x").unwrap();
    let e = build_pack(t.path()).unwrap_err();
    assert!(e.code == ErrorCode::Invalid && e.message.contains("more than 64 folders deep"), "{e:?}");
    let out = format!("d/{}", "e/".repeat(64));
    assert!(build_pack_excluding(t.path(), &[out]).is_ok(), "left out, it is in nobody's way");
}

#[test]
fn a_file_installed_under_a_name_no_disk_can_store_is_refused_here() {
    let t = tempfile::tempdir().unwrap();
    fs::create_dir(t.path().join("d")).unwrap();
    fs::write(t.path().join("d/f"), "x").unwrap();
    for (len, ok) in [(255, true), (256, false)] {
        fs::write(t.path().join("pack.json"), MANIFEST.replace("horizon/d/", &format!("horizon/{}/", "n".repeat(len)))).unwrap();
        assert_eq!(build_pack(t.path()).map(|_| ()).map_err(|e| e.message.contains("255 letters")), if ok { Ok(()) } else { Err(true) }, "{len}");
    }
}
