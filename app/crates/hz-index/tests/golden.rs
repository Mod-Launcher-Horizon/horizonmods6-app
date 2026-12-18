//! The golden vector: an index signed with the public dev seed (32 bytes of 0x49). The index workflow's TypeScript signer
//! must produce the same signature for the same payload, so both sides canonicalise identically (index-signing §7).
use hz_index::IndexVerifier;

#[test]
#[cfg(debug_assertions)] // release builds do not trust the dev key
fn golden_index_verifies_with_the_dev_key() {
    let raw = include_str!("golden-index.json");
    let index = IndexVerifier::embedded().expect("keys").verify(raw).expect("golden vector verifies");
    assert_eq!((index.seq, index.mods.len()), (1, 2));
    assert!(index.is_revoked("bad/actor", "1.0.0"));
}

#[test]
fn golden_index_signature_is_over_the_canonical_payload() {
    let doc: serde_json::Value = serde_json::from_str(include_str!("golden-index.json")).unwrap();
    let canon = hz_atlas::canon::canonical_json(&doc["index"]);
    // Sorted keys, no whitespace: what a TypeScript canonicalJson must also produce.
    assert!(canon.starts_with(r#"{"expiresAt":"2026-12-31T10:00:00Z","issuedAt":"2026-12-17T10:00:00Z","kind":"horizon.index","mods":[{"ident":"novaridge/dusk""#), "{canon}");
}
