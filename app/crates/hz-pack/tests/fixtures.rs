//! Runs the shared fixtures that the TypeScript validator is also tested against.
use hz_pack::validate;
use serde_json::Value;
use std::path::PathBuf;

fn dir(kind: &str) -> Vec<(String, Value)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../shared/fixtures/packs").join(kind);
    let mut out = Vec::new();
    for e in std::fs::read_dir(&root).expect("fixtures dir") {
        let p = e.expect("entry").path();
        out.push((p.display().to_string(), serde_json::from_str(&std::fs::read_to_string(&p).expect("read")).expect("json")));
    }
    assert!(!out.is_empty());
    out
}

#[test]
fn valid_fixtures_pass() {
    for (name, v) in dir("valid") {
        assert!(validate(&v).is_ok(), "{name}: {:?}", validate(&v).err());
    }
}

#[test]
fn invalid_fixtures_fail_with_expected_code() {
    for (name, mut v) in dir("invalid") {
        let expect = v.as_object_mut().and_then(|o| o.remove("_expect")).expect("_expect");
        let issues = validate(&v).expect_err(&name);
        assert!(issues.iter().any(|i| Some(i.code) == expect.as_str()), "{name}: expected {expect}, got {issues:?}");
    }
}
