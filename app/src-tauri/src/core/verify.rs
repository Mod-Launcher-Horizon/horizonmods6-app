//! Proof that the applicant owns the repository they linked in a creator application.
//! GitHub, GitLab and Codeberg: the server runs the OAuth sign-in in the browser. Radicle: the Radicle key signs a server challenge here, on this computer.
use super::api::ApiRequest;
use super::{Backend, Res, browser};
use crate::error::invalid;
use serde_json::{Value, json};
use ssh_key::{HashAlg, LineEnding, PrivateKey};
use std::path::PathBuf;

/// Must match the namespace the server accepts.
const NAMESPACE: &str = "horizonmods";
/// The forges whose sign-in the server runs; each answers `<forge>_off` until the server has its OAuth app.
const OAUTH_FORGES: [&str; 3] = ["github", "gitlab", "codeberg"];
const B58: &[u8] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";

fn base58(bytes: &[u8]) -> String {
    let mut digits: Vec<u8> = Vec::new();
    for &b in bytes {
        let mut carry = u32::from(b);
        for d in digits.iter_mut() {
            carry += u32::from(*d) << 8;
            *d = (carry % 58) as u8;
            carry /= 58;
        }
        while carry > 0 {
            digits.push((carry % 58) as u8);
            carry /= 58;
        }
    }
    let zeros = bytes.iter().take_while(|&&b| b == 0).count();
    let mut out = "1".repeat(zeros);
    out.extend(digits.iter().rev().map(|&d| B58[usize::from(d)] as char));
    out
}

fn radicle_key_path() -> Res<PathBuf> {
    let home = std::env::var_os("RAD_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(|h| PathBuf::from(h).join(".radicle")))
        .ok_or_else(|| invalid("Could not find your Radicle folder."))?;
    Ok(home.join("keys").join("radicle"))
}

/// Signs `challenge` with the Radicle key at `path`; returns the did:key and the SSH signature (PEM).
fn sign_challenge(path: &std::path::Path, passphrase: &str, challenge: &str) -> Res<(String, String)> {
    let text = std::fs::read_to_string(path).map_err(|_| invalid("No Radicle key found. Install Radicle and run rad auth first."))?;
    let mut key = PrivateKey::from_openssh(text).map_err(|_| invalid("Could not read the Radicle key."))?;
    if key.is_encrypted() {
        if passphrase.is_empty() {
            return Err(invalid("Your Radicle key has a passphrase. Enter it below; it is used once, on this computer, and never stored."));
        }
        key = key.decrypt(passphrase.as_bytes()).map_err(|_| invalid("That passphrase does not open the Radicle key."))?;
    }
    let ed = key.public_key().key_data().ed25519().ok_or_else(|| invalid("The Radicle key is not an ed25519 key."))?;
    let mut multicodec = vec![0xed, 0x01];
    multicodec.extend_from_slice(ed.as_ref());
    let signature = key
        .sign(NAMESPACE, HashAlg::Sha512, challenge.as_bytes())
        .and_then(|s| s.to_pem(LineEnding::LF))
        .map_err(|_| invalid("Could not sign with the Radicle key."))?;
    Ok((format!("did:key:z{}", base58(&multicodec)), signature))
}

impl Backend {
    /// Opens the sign-in of `forge` (github, gitlab or codeberg) in the browser; the server records the result and the UI re-reads the status.
    /// `link` names the repository to prove; only an approved creator can choose one, an application that is still waiting keeps its own link.
    pub fn workshop_verify_forge(&self, forge: &str, link: Option<&str>) -> Res<Value> {
        if !OAUTH_FORGES.contains(&forge) {
            return Err(invalid("Choose GitHub, GitLab or Codeberg."));
        }
        let (token, _) = self.require_member()?;
        let text = self.gateway(ApiRequest::json("POST", String::new(), &json!({ "link": link.map(str::trim).filter(|l| !l.is_empty()) })).with_token(Some(token)), &format!("creator/request/{forge}"))?;
        let url = serde_json::from_str::<Value>(&text).ok().and_then(|v| v["url"].as_str().map(str::to_owned)).ok_or_else(|| invalid("The server sent something unexpected."))?;
        browser::open(&url)?;
        self.workshop_creator_status()
    }

    pub fn workshop_verify_radicle(&self, rid: &str, passphrase: &str) -> Res<Value> {
        let (token, _) = self.require_member()?;
        let text = self.gateway(ApiRequest::json("POST", String::new(), &json!({})).with_token(Some(token.clone())), "creator/request/radicle/challenge")?;
        let challenge = serde_json::from_str::<Value>(&text).ok().and_then(|v| v["challenge"].as_str().map(str::to_owned)).ok_or_else(|| invalid("The server sent something unexpected."))?;
        let (did, signature) = sign_challenge(&radicle_key_path()?, passphrase, &challenge)?;
        let body = json!({ "rid": rid.trim(), "did": did, "challenge": challenge, "signature": signature });
        self.gateway(ApiRequest::json("POST", String::new(), &body).with_token(Some(token)), "creator/request/radicle")?;
        self.workshop_creator_status()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn did_key_matches_the_radicle_format() {
        // A real identity made by rad auth: its public key and the DID that rad self printed for it.
        let mut raw = vec![0xed, 0x01];
        raw.extend(hex::decode("a9ab82d384b1ae1088dd48e49b88b7b65d1af4284eed06db2e44e174290604d1").unwrap());
        assert_eq!(format!("did:key:z{}", base58(&raw)), "did:key:z6Mkqsadb56wtT322PvGJhDWRSxSSuUZ8g8V39qnSvjmz5Gt");
    }

    #[test]
    fn signs_with_a_key_file_and_asks_for_a_passphrase_only_when_needed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("radicle");
        let mut rng = ssh_key::rand_core::UnwrapErr(ssh_key::getrandom::SysRng);
        let key = PrivateKey::random(&mut rng, ssh_key::Algorithm::Ed25519).unwrap();
        std::fs::write(&path, key.to_openssh(LineEnding::LF).unwrap().as_bytes()).unwrap();
        let (did, pem) = sign_challenge(&path, "", "challenge-1").unwrap();
        assert!(did.starts_with("did:key:z6Mk") && pem.starts_with("-----BEGIN SSH SIGNATURE-----"));
        let sig = ssh_key::SshSig::from_pem(&pem).unwrap();
        key.public_key().verify(NAMESPACE, b"challenge-1", &sig).unwrap();

        let locked = key.encrypt(&mut rng, "pw").unwrap();
        std::fs::write(&path, locked.to_openssh(LineEnding::LF).unwrap().as_bytes()).unwrap();
        assert!(sign_challenge(&path, "", "c").unwrap_err().to_string().contains("passphrase"));
        assert!(sign_challenge(&path, "nope", "c").is_err());
        assert!(sign_challenge(&path, "pw", "c").is_ok());
    }
}
