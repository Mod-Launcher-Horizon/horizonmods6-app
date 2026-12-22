//! Checks a signed index. Two envelopes, one payload (`index`, which must say `kind: "horizon.index"`):
//! - production, keyless: `{ index, bundle }`, a Sigstore bundle over the canonical JSON of `index`, signed by the pinned
//!   index workflow (see `keyless`);
//! - development and tests: `{ index, keyId, signature }`, ed25519 with a key from `keys::EMBEDDED`, which is empty in
//!   release builds, so release builds accept keyless signatures only.
use crate::keyless::KeylessVerifier;
use crate::keys::EMBEDDED;
use hz_atlas::canon::canonical_json;
use crate::model::Index;
use crate::time::parse_utc;
use hz_atlas::Verifier;
use hz_kernel::{AppError, ErrorCode};
use std::sync::{Arc, RwLock};

pub const KIND: &str = "horizon.index";

/// The longest an index may be valid for. The index workflow signs for 14 days (`LIFETIME_DAYS` in the index repository's
/// build); a day more allows for a slow run. Without a limit, one signed index could stay valid, and hide later revocations,
/// for as long as its signer wrote.
pub const MAX_LIFETIME_SECS: i64 = 15 * 86_400;

pub struct IndexVerifier {
    inner: Verifier,
    has_keys: bool,
    /// Swappable: a refreshed Sigstore trusted root replaces it while the app runs.
    keyless: RwLock<Option<Arc<KeylessVerifier>>>,
}

fn invalid(msg: &str) -> AppError {
    AppError::new(ErrorCode::Invalid, msg)
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl IndexVerifier {
    /// ed25519 keys only (development and tests); no keyless signer.
    pub fn new(keys: &[(&str, [u8; 32])]) -> Result<Self, AppError> {
        Ok(Self { inner: Verifier::new(keys)?, has_keys: !keys.is_empty(), keyless: RwLock::new(None) })
    }

    /// Also accept keyless signatures from this signer.
    pub fn with_keyless(self, keyless: KeylessVerifier) -> Self {
        self.set_keyless(keyless);
        self
    }

    /// Replaces the keyless signer, e.g. with the same policy over a newer Sigstore trusted root.
    pub fn set_keyless(&self, keyless: KeylessVerifier) {
        *self.keyless.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(keyless));
    }

    /// What this build trusts: the production keyless signer, with the Sigstore trusted root it was built with, and (in
    /// debug builds only) the development key.
    pub fn embedded() -> Result<Self, AppError> {
        Ok(Self::new(EMBEDDED)?.with_keyless(KeylessVerifier::embedded()?))
    }

    /// Something can be verified. When false, callers keep today's behaviour instead of blocking installs.
    pub fn enabled(&self) -> bool {
        self.has_keys || self.keyless().is_some()
    }

    /// The current keyless signer, if this verifier accepts keyless signatures.
    pub fn keyless(&self) -> Option<Arc<KeylessVerifier>> {
        self.keyless.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Verifies the signature, then the payload's kind, schema, timestamps and hash formats.
    pub fn verify(&self, raw: &str) -> Result<Index, AppError> {
        let doc: serde_json::Value = serde_json::from_str(raw).map_err(|e| AppError::new(ErrorCode::Invalid, e.to_string()))?;
        let value = match (doc.get("bundle"), doc.get("index")) {
            (Some(bundle), Some(index)) => {
                let keyless = self.keyless().ok_or_else(|| AppError::new(ErrorCode::Signature, "this build does not accept keyless signatures"))?;
                keyless.verify_bytes(canonical_json(index).as_bytes(), bundle)?;
                index.clone()
            }
            _ => self.inner.verify_envelope(raw, "index")?,
        };
        if value.get("kind").and_then(|k| k.as_str()) != Some(KIND) {
            return Err(AppError::new(ErrorCode::Signature, "not a mod index (wrong kind)"));
        }
        let index: Index = serde_json::from_value(value).map_err(|e| AppError::new(ErrorCode::Invalid, e.to_string()))?;
        if index.schema != 1 {
            return Err(AppError::new(ErrorCode::Unsupported, "unsupported index schema").with("schema", index.schema));
        }
        let (Some(issued), Some(expires)) = (parse_utc(&index.issued_at), parse_utc(&index.expires_at)) else {
            return Err(invalid("issuedAt and expiresAt must be UTC timestamps"));
        };
        if expires <= issued {
            return Err(invalid("expiresAt must be after issuedAt"));
        }
        if expires - issued > MAX_LIFETIME_SECS {
            return Err(invalid("an index may not be valid for more than 15 days").with("issuedAt", &index.issued_at).with("expiresAt", &index.expires_at));
        }
        for m in &index.mods {
            for r in &m.releases {
                let bad = !is_hex64(&r.archive.sha256)
                    || r.files.iter().any(|f| !is_hex64(&f.sha256))
                    || r.all_files.as_ref().is_some_and(|a| !is_hex64(&a.sha256) || a.count < r.files.len() as u64)
                    || r.files.windows(2).any(|w| w[0].path >= w[1].path);
                if bad {
                    return Err(invalid("release hashes must be lowercase sha256 and files sorted by path without repeats").with("release", format!("{}@{}", m.ident, r.rev)));
                }
            }
        }
        Ok(index)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use ed25519_dalek::{Signer, SigningKey};
    use hz_atlas::canon::canonical_json;
    use serde_json::{Value, json};

    pub const DEV_SEED: [u8; 32] = [0x49; 32];

    pub fn index_json(seq: u64) -> Value {
        json!({"kind":"horizon.index","schema":1,"seq":seq,"issuedAt":"2026-12-17T10:00:00Z","expiresAt":"2026-12-31T10:00:00Z",
            "source":{"repo":"horizonmods6-index","run":"1"},
            "mods":[
                {"ident":"novaridge/dusk","revoked":null,"releases":[
                    {"rev":"2.1.0","channel":"stable","builds":["1.0.2.1"],
                     "archive":{"sha256":"a".repeat(64),"size":3,"at":"github:novaridge/dusk@0123456789abcdef0123456789abcdef01234567:dusk.hzpack"},
                     "files":[{"path":"native/dusk.dll","sha256":"b".repeat(64),"size":1},{"path":"pack.json","sha256":"c".repeat(64),"size":2}],
                     "review":{"approvedBy":"mod-a","approvedAt":"2026-12-17T09:00:00Z","checkRun":"https://github.com/x/y/actions/runs/1"},
                     "authorSig":null,"revoked":null},
                    {"rev":"2.2.0","channel":"stable","builds":["1.0.2.1"],
                     "archive":{"sha256":"d".repeat(64),"size":3,"at":"github:novaridge/dusk@0123456789abcdef0123456789abcdef01234567:dusk2.hzpack"},
                     "files":[],"revoked":{"at":"2026-12-17T09:30:00Z","reason":"malware","ref":"rev-12"}},
                    {"rev":"3.0.0-beta.1","channel":"beta","archive":{"sha256":"e".repeat(64),"size":3,"at":"x"},"files":[]},
                    {"rev":"9.0.0","channel":"stable","archive":{"sha256":"0".repeat(64),"size":3,"at":"x"},"files":[],"withdrawn":true}]},
                {"ident":"bad/actor","revoked":{"at":"2026-12-16T00:00:00Z","reason":"stolen work"},"releases":[
                    {"rev":"1.0.0","archive":{"sha256":"f".repeat(64),"size":1,"at":"x"},"files":[]}]}]})
    }

    pub fn sign(index: &Value, seed: [u8; 32], key_id: &str) -> String {
        let sig = SigningKey::from_bytes(&seed).sign(canonical_json(index).as_bytes());
        json!({"index":index,"keyId":key_id,"signature":STANDARD.encode(sig.to_bytes())}).to_string()
    }

    pub fn verifier() -> IndexVerifier {
        IndexVerifier::new(&[("k1", SigningKey::from_bytes(&[1; 32]).verifying_key().to_bytes())]).unwrap()
    }

    #[test]
    fn embedded_dev_key_matches_known_seed() {
        assert_eq!(SigningKey::from_bytes(&DEV_SEED).verifying_key().to_bytes(), crate::keys::DEV_PUBLIC_KEY);
        let v = IndexVerifier::embedded().unwrap();
        assert!(v.enabled());
        assert_eq!(v.verify(&sign(&index_json(1), DEV_SEED, crate::keys::DEV_KEY_ID)).unwrap().mods.len(), 2);
    }

    #[test]
    fn atlas_keys_and_atlas_documents_do_not_pass() {
        // Signed by the Atlas dev key: unknown to the index table.
        let raw = sign(&index_json(1), [0x44; 32], hz_atlas::keys::DEV_KEY_ID);
        assert_eq!(IndexVerifier::embedded().unwrap().verify(&raw).unwrap_err().message, "unknown keyId");
        // Correctly signed, but not an index.
        let mut v = index_json(1);
        v["kind"] = json!("horizon.atlas");
        assert_eq!(verifier().verify(&sign(&v, [1; 32], "k1")).unwrap_err().code, ErrorCode::Signature);
    }

    #[test]
    fn tampering_and_bad_payloads_fail() {
        let mut doc: Value = serde_json::from_str(&sign(&index_json(1), [1; 32], "k1")).unwrap();
        doc["index"]["mods"][0]["releases"][0]["archive"]["sha256"] = json!("0".repeat(64));
        assert_eq!(verifier().verify(&doc.to_string()).unwrap_err().code, ErrorCode::Signature);

        for (path, val, code) in [
            ("schema", json!(2), ErrorCode::Unsupported),
            ("expiresAt", json!("2026-12-01T00:00:00Z"), ErrorCode::Invalid),
            ("issuedAt", json!("yesterday"), ErrorCode::Invalid),
        ] {
            let mut v = index_json(1);
            v[path] = val;
            assert_eq!(verifier().verify(&sign(&v, [1; 32], "k1")).unwrap_err().code, code, "{path}");
        }
        let mut v = index_json(1);
        v["mods"][0]["releases"][0]["files"] = json!([{"path":"b","sha256":"b".repeat(64),"size":1},{"path":"a","sha256":"b".repeat(64),"size":1}]);
        assert_eq!(verifier().verify(&sign(&v, [1; 32], "k1")).unwrap_err().code, ErrorCode::Invalid);
        // a list given as one hash: the hash must be one, and it can't stand for fewer files than are named
        for (all, ok) in [(json!({"count": 200, "sha256": "a".repeat(64)}), true), (json!({"count": 200, "sha256": "A"}), false), (json!({"count": 1, "sha256": "a".repeat(64)}), false)] {
            let mut v = index_json(1);
            v["mods"][0]["releases"][0]["allFiles"] = all.clone();
            assert_eq!(verifier().verify(&sign(&v, [1; 32], "k1")).is_ok(), ok, "{all}");
        }
    }

    #[test]
    fn an_index_is_valid_for_at_most_fifteen_days() {
        // issued 2026-12-17T10:00:00Z
        for (expires, ok) in [("2027-01-01T10:00:00Z", true), ("2027-01-01T10:00:01Z", false), ("2027-12-17T10:00:00Z", false)] {
            let mut v = index_json(1);
            v["expiresAt"] = json!(expires);
            let got = verifier().verify(&sign(&v, [1; 32], "k1"));
            assert_eq!(got.is_ok(), ok, "{expires}");
            if !ok {
                assert_eq!(got.unwrap_err().code, ErrorCode::Invalid);
            }
        }
    }

    #[test]
    fn lookups() {
        let i = verifier().verify(&sign(&index_json(1), [1; 32], "k1")).unwrap();
        assert_eq!(i.latest("novaridge/dusk", "stable").unwrap().rev, "2.1.0"); // 2.2.0 is revoked, 9.0.0 withdrawn
        assert!(!i.is_revoked("novaridge/dusk", "9.0.0"), "withdrawn is not revoked");
        assert_eq!(i.latest("novaridge/dusk", "beta").unwrap().rev, "3.0.0-beta.1");
        assert!(i.latest("bad/actor", "stable").is_none());
        assert!(i.is_revoked("novaridge/dusk", "2.2.0") && i.is_revoked("bad/actor", "1.0.0") && !i.is_revoked("novaridge/dusk", "2.1.0"));
        assert!(!i.is_revoked("someone/else", "1.0.0"));
        assert_eq!(i.by_archive(&"A".repeat(64)).unwrap().1.rev, "2.1.0");
        assert_eq!(i.revoked_among([("novaridge/dusk", "2.1.0"), ("novaridge/dusk", "2.2.0"), ("bad/actor", "1.0.0")]), [("novaridge/dusk", "2.2.0"), ("bad/actor", "1.0.0")]);
    }

    /// Writes tests/golden-index.json when HZ_WRITE_GOLDEN=1; the golden test then checks it stays valid.
    #[test]
    fn write_golden_vector() {
        if std::env::var("HZ_WRITE_GOLDEN").as_deref() == Ok("1") {
            let raw = sign(&index_json(1), DEV_SEED, crate::keys::DEV_KEY_ID);
            let pretty = serde_json::to_string_pretty(&serde_json::from_str::<Value>(&raw).unwrap()).unwrap();
            std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden-index.json"), pretty + "\n").unwrap();
        }
    }

    #[test]
    fn an_empty_key_table_is_disabled() {
        assert!(!IndexVerifier::new(&[]).unwrap().enabled());
    }

    /// A release build: no ed25519 key, only the production keyless signer.
    fn release_like() -> IndexVerifier {
        IndexVerifier::new(&[]).unwrap().with_keyless(crate::keyless::KeylessVerifier::embedded().unwrap())
    }

    #[test]
    fn release_builds_accept_keyless_signatures_only() {
        let v = release_like();
        assert!(v.enabled() && v.keyless().is_some());
        // The development key's envelope is refused.
        let e = v.verify(&sign(&index_json(1), DEV_SEED, crate::keys::DEV_KEY_ID)).unwrap_err();
        assert_eq!((e.code, e.message.as_str()), (ErrorCode::Signature, "unknown keyId"));
        // A real Sigstore bundle, but from another workflow and over other bytes: refused.
        let bundle: Value = serde_json::from_str(include_str!("../tests/data/sigstore/workflow.sigstore.json")).unwrap();
        let e = v.verify(&json!({"index": index_json(1), "bundle": bundle}).to_string()).unwrap_err();
        assert_eq!(e.code, ErrorCode::Signature);
        // A verifier without a keyless signer refuses bundles outright.
        let e = verifier().verify(&json!({"index": index_json(1), "bundle": bundle}).to_string()).unwrap_err();
        assert_eq!(e.message, "this build does not accept keyless signatures");
    }
}
