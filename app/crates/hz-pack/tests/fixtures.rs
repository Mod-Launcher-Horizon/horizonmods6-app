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
fn a_file_that_is_no_pack_is_refused_in_plain_words() {
    let read = |bytes: &[u8]| hz_pack::archive::read_manifest(std::io::Cursor::new(bytes.to_vec())).unwrap_err().message;
    assert!(read(b"half a download").starts_with("This file is damaged or is not a mod pack."));
    let empty_zip = [b"PK\x05\x06".as_slice(), &[0; 18]].concat();
    assert!(read(&empty_zip).contains("no pack.json"));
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

#[test]
fn review_notes_pass_and_are_returned_like_the_typescript_twin() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../shared/fixtures/packs/valid/v2-plugin.json");
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("read")).expect("json");
    v["features"]["network"] = Value::Bool(true);
    v["reuses"].as_array_mut().expect("reuses").push(serde_json::json!({
        "name": "Engine", "url": "https://example.org/e", "author": "Nova Ridge", "licence": "CC-BY-NC-4.0", "modified": false
    }));
    let (_, notes) = hz_pack::validate_full(&v).expect("passes");
    let mut codes: Vec<_> = notes.iter().map(|i| i.code).collect();
    codes.sort_unstable();
    assert_eq!(codes, ["network_declared", "reuse_nc"]);
    assert!(notes.iter().all(|i| i.review));
}

#[test]
fn schema_1_keeps_the_loose_blurb_match() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../shared/fixtures/packs/valid/plugin-basic.json");
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("read")).expect("json");
    v["blurb"] = Value::from("Annual lighting pack.");
    v["credits"] = serde_json::json!([{ "who": "Ann", "role": "author" }]);
    assert!(validate(&v).is_ok());
}
