use std::process::Command;

fn hz_pack(args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_hz-pack")).args(args).output().unwrap();
    (out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)))
}

#[test]
fn builds_the_folder_into_a_pack_and_names_what_is_wrong() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path().to_str().unwrap();
    let (ok, said) = hz_pack(&["build", dir]);
    assert!(!ok && said.contains("no pack.json"), "{said}");
    std::fs::create_dir(t.path().join("d")).unwrap();
    std::fs::write(t.path().join("d/a.txt"), "x").unwrap();
    std::fs::write(t.path().join("pack.json"), include_str!("pack.json")).unwrap();
    let out = t.path().join("made.hzpack");
    let (ok, said) = hz_pack(&["build", dir, "-o", out.to_str().unwrap()]);
    assert!(ok, "{said}");
    assert!(std::fs::read(&out).unwrap().starts_with(b"PK"));
    assert!(!hz_pack(&["nonsense"]).0);
}
