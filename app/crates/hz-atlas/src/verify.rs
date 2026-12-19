use crate::canon::canonical_json;
use crate::keys::EMBEDDED;
use crate::model::Atlas;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signature, VerifyingKey};
use hz_kernel::{AppError, ErrorCode};
use serde_json::Value;

/// Checks `SignedAtlas` documents against a table of trusted keys.
pub struct Verifier {
    keys: Vec<(String, VerifyingKey)>,
}

fn sig_err(msg: &str) -> AppError {
    AppError::new(ErrorCode::Signature, msg)
}

impl Verifier {
    pub fn new(keys: &[(&str, [u8; 32])]) -> Result<Self, AppError> {
        let keys = keys
            .iter()
            .map(|(id, k)| {
                VerifyingKey::from_bytes(k).map(|vk| ((*id).to_owned(), vk)).map_err(|_| sig_err("invalid public key").with("keyId", id))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { keys })
    }

    pub fn embedded() -> Result<Self, AppError> {
        Self::new(EMBEDDED)
    }

    /// Checks a signed envelope `{ <field>: payload, keyId, signature }`: the key is one of this verifier's, and the
    /// signature covers the canonical JSON of the payload. Returns the payload, still to be parsed and checked by the caller.
    /// The Atlas and the signed mod index use the same envelope with different fields and separate key tables.
    pub fn verify_envelope(&self, raw: &str, payload_field: &str) -> Result<Value, AppError> {
        let mut doc: Value = serde_json::from_str(raw).map_err(|e| AppError::new(ErrorCode::Invalid, e.to_string()))?;
        let field = |name: &str| doc.get(name).ok_or_else(|| AppError::new(ErrorCode::Invalid, "malformed signed document").with("missing", name));
        let key_id = field("keyId")?.as_str().ok_or_else(|| sig_err("keyId must be a string"))?;
        let sig_b64 = field("signature")?.as_str().ok_or_else(|| sig_err("signature must be a string"))?;
        let payload = field(payload_field)?;

        let key = self.keys.iter().find(|(id, _)| id == key_id).map(|(_, k)| k).ok_or_else(|| sig_err("unknown keyId").with("keyId", key_id))?;
        let sig_bytes = STANDARD.decode(sig_b64).map_err(|_| sig_err("signature is not base64"))?;
        let sig = Signature::from_slice(&sig_bytes).map_err(|_| sig_err("signature has the wrong length"))?;
        key.verify_strict(canonical_json(payload).as_bytes(), &sig).map_err(|_| sig_err("signature does not match"))?;
        Ok(doc[payload_field].take())
    }

    /// Verifies the signature over the canonical `atlas` object, then parses it.
    pub fn verify(&self, raw: &str) -> Result<Atlas, AppError> {
        let atlas_value = &self.verify_envelope(raw, "atlas")?;
        let atlas: Atlas = serde_json::from_value(atlas_value.clone()).map_err(|e| AppError::new(ErrorCode::Invalid, e.to_string()))?;
        if atlas.schema != 1 || atlas.game != "horizon" {
            return Err(AppError::new(ErrorCode::Unsupported, "unsupported atlas schema or game"));
        }
        Ok(atlas)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use serde_json::json;

    pub const DEV_SEED: [u8; 32] = [0x44; 32];

    pub fn atlas_json() -> Value {
        json!({"schema":1,"game":"horizon","issuedAt":"2026-12-01T00:00:00Z","builds":[
            {"id":"b1","exeVersion":"1.0.2.1","exeSha256":"a".repeat(64),"hooks":["h"]},
            {"id":"b2","exeVersion":"1.0.3","hooks":[],"deploy":"copy","notes":"n"}]})
    }

    pub fn sign(atlas: &Value, seed: [u8; 32], key_id: &str) -> String {
        let sig = SigningKey::from_bytes(&seed).sign(canonical_json(atlas).as_bytes());
        json!({"atlas":atlas,"keyId":key_id,"signature":STANDARD.encode(sig.to_bytes())}).to_string()
    }

    fn verifier(seed: [u8; 32]) -> Verifier {
        Verifier::new(&[("k1", SigningKey::from_bytes(&seed).verifying_key().to_bytes())]).unwrap()
    }

    #[test]
    fn embedded_dev_key_matches_known_seed() {
        assert_eq!(SigningKey::from_bytes(&DEV_SEED).verifying_key().to_bytes(), crate::keys::DEV_PUBLIC_KEY);
        let raw = sign(&atlas_json(), DEV_SEED, crate::keys::DEV_KEY_ID);
        assert_eq!(Verifier::embedded().unwrap().verify(&raw).unwrap().builds.len(), 2);
    }

    #[test]
    fn valid_signature_ignores_key_order_and_whitespace() {
        let raw = sign(&atlas_json(), [1; 32], "k1");
        let pretty = serde_json::to_string_pretty(&serde_json::from_str::<Value>(&raw).unwrap()).unwrap();
        let atlas = verifier([1; 32]).verify(&pretty).unwrap();
        assert_eq!(atlas.builds[1].notes, "n");
    }

    #[test]
    fn tampered_payload_fails() {
        let mut doc: Value = serde_json::from_str(&sign(&atlas_json(), [1; 32], "k1")).unwrap();
        doc["atlas"]["builds"][0]["hooks"] = json!(["evil"]);
        let e = verifier([1; 32]).verify(&doc.to_string()).unwrap_err();
        assert_eq!(e.code, ErrorCode::Signature);
    }

    #[test]
    fn wrong_key_and_unknown_key_id_fail() {
        let raw = sign(&atlas_json(), [2; 32], "k1");
        assert_eq!(verifier([1; 32]).verify(&raw).unwrap_err().code, ErrorCode::Signature);
        let raw = sign(&atlas_json(), [1; 32], "other");
        let e = verifier([1; 32]).verify(&raw).unwrap_err();
        assert_eq!((e.code, e.message.as_str()), (ErrorCode::Signature, "unknown keyId"));
    }

    #[test]
    fn malformed_inputs() {
        let v = verifier([1; 32]);
        assert_eq!(v.verify("nope").unwrap_err().code, ErrorCode::Invalid);
        assert_eq!(v.verify(r#"{"atlas":{}}"#).unwrap_err().code, ErrorCode::Invalid);
        let bad_sig = json!({"atlas":atlas_json(),"keyId":"k1","signature":"!!"}).to_string();
        assert_eq!(v.verify(&bad_sig).unwrap_err().code, ErrorCode::Signature);
        let mut a = atlas_json();
        a["schema"] = json!(2);
        assert_eq!(v.verify(&sign(&a, [1; 32], "k1")).unwrap_err().code, ErrorCode::Unsupported);
    }
}
