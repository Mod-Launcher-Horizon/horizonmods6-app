//! Keyless verification (Sigstore): the index is signed by the `sign-index.yml` workflow on `main` of the index repository
//! with a short-lived certificate for that workflow's identity, recorded in the public Rekor log. There is no long-lived
//! key. A signature proves *which workflow* signed, not that anyone approved: branch protection on that repository is
//! what makes the workflow trustworthy.
//!
//! A bundle is accepted only when it verifies against the Sigstore trusted root (certificate chain, certificate
//! transparency, Rekor inclusion proof) **and** every pin below holds.
use hz_kernel::{AppError, ErrorCode};
use sigstore_trust_root::{SIGSTORE_PRODUCTION_TRUSTED_ROOT, TrustedRoot};
use sigstore_verify::types::{Artifact, Bundle};
use sigstore_verify::{IdentityMatcher, VerificationPolicy, Verifier};

pub const GITHUB_ISSUER: &str = "https://token.actions.githubusercontent.com";

/// Who may sign the index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeylessPolicy {
    /// The certificate identity (SAN): `https://github.com/<owner>/<repo>/.github/workflows/<file>@<ref>`.
    pub identity: String,
    pub issuer: String,
    /// The owner's immutable numeric id: survives a rename, so a re-registered name cannot take over.
    pub owner_id: String,
    /// The repository's immutable numeric id, once the repository exists.
    pub repo_id: Option<String>,
    pub git_ref: String,
    /// Events allowed to start the signing run.
    pub triggers: Vec<String>,
}

/// The `Mod-Launcher-Horizon` organisation (`gh api orgs/Mod-Launcher-Horizon --jq .id`).
pub const ORG_ID: &str = "365477539";
/// The index repository's numeric id (`gh api repos/Mod-Launcher-Horizon/horizonmods6-index --jq .id`), so a repository
/// deleted and created again under the same name can never sign.
pub const INDEX_REPO_ID: Option<&str> = Some("1501879070");

impl KeylessPolicy {
    /// The production signer: `sign-index.yml` on `main` of the public index repository, on a GitHub-hosted runner,
    /// started by the gateway (workflow_dispatch) or the daily schedule.
    pub fn production() -> Self {
        Self {
            identity: "https://github.com/Mod-Launcher-Horizon/horizonmods6-index/.github/workflows/sign-index.yml@refs/heads/main".into(),
            issuer: GITHUB_ISSUER.into(),
            owner_id: ORG_ID.into(),
            repo_id: INDEX_REPO_ID.map(str::to_owned),
            git_ref: "refs/heads/main".into(),
            triggers: vec!["workflow_dispatch".into(), "schedule".into()],
        }
    }
}

pub struct KeylessVerifier {
    verifier: Verifier,
    policy: KeylessPolicy,
}

fn sig_err(msg: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::Signature, msg)
}

impl KeylessVerifier {
    /// `trusted_root`: Sigstore's trusted_root.json (the embedded production root, or a newer one fetched through TUF).
    pub fn new(trusted_root: &str, policy: KeylessPolicy) -> Result<Self, AppError> {
        let root = TrustedRoot::from_json(trusted_root).map_err(|e| sig_err("unusable Sigstore trusted root").with("error", e))?;
        let verifier = Verifier::new(&root).map_err(|e| sig_err("unusable Sigstore trusted root").with("error", e))?;
        Ok(Self { verifier, policy })
    }

    /// The same, from an already parsed root (a refreshed one).
    pub fn from_root(root: &TrustedRoot, policy: KeylessPolicy) -> Result<Self, AppError> {
        let verifier = Verifier::new(root).map_err(|e| sig_err("unusable Sigstore trusted root").with("error", e))?;
        Ok(Self { verifier, policy })
    }

    /// The production policy with the trusted root this build was made with.
    pub fn embedded() -> Result<Self, AppError> {
        Self::new(SIGSTORE_PRODUCTION_TRUSTED_ROOT, KeylessPolicy::production())
    }

    pub fn policy(&self) -> &KeylessPolicy {
        &self.policy
    }

    /// Verifies that `bundle` signs exactly `bytes`, by the pinned workflow.
    pub fn verify_bytes(&self, bytes: &[u8], bundle: &serde_json::Value) -> Result<(), AppError> {
        self.verify_artifact(Artifact::from(bytes), bundle)
    }

    pub(crate) fn verify_artifact(&self, artifact: Artifact<'_>, bundle: &serde_json::Value) -> Result<(), AppError> {
        let bundle = Bundle::from_json(&bundle.to_string()).map_err(|e| sig_err("malformed signature bundle").with("error", e))?;
        let p = &self.policy;
        let sigstore = VerificationPolicy::new(IdentityMatcher::Uri(p.identity.clone()), p.issuer.clone());
        let result = self.verifier.verify(artifact, &bundle, &sigstore).map_err(|e| sig_err("signature does not verify").with("error", e))?;
        let claims = &result.certificate().ok_or_else(|| sig_err("no signing certificate"))?.ci_claims;
        let pin = |name: &str, got: Option<&String>, want: &str| {
            if got.map(String::as_str) == Some(want) { Ok(()) } else { Err(sig_err("signer does not match").with("claim", name).with("got", got.map(String::as_str).unwrap_or("none"))) }
        };
        pin("source repository owner id", claims.source_repository_owner_identifier.as_ref(), &p.owner_id)?;
        if let Some(id) = &p.repo_id {
            pin("source repository id", claims.source_repository_identifier.as_ref(), id)?;
        }
        pin("source repository ref", claims.source_repository_ref.as_ref(), &p.git_ref)?;
        pin("runner environment", claims.runner_environment.as_ref(), "github-hosted")?;
        let trigger = claims.build_trigger.as_deref().unwrap_or("none");
        if !p.triggers.iter().any(|t| t == trigger) {
            return Err(sig_err("signer does not match").with("claim", "build trigger").with("got", trigger));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sigstore_verify::types::{Sha256Hash, SignatureContent};

    const WORKFLOW: &str = include_str!("../tests/data/sigstore/workflow.sigstore.json");
    const PERSON: &str = include_str!("../tests/data/sigstore/person.sigstore.json");
    const PERSON_FILE: &[u8] = include_bytes!("../tests/data/sigstore/person.txt");

    /// The signer of the real workflow bundle: trailofbits/rfc8785.py's release workflow at tag v0.1.2.
    fn workflow_policy() -> KeylessPolicy {
        KeylessPolicy {
            identity: "https://github.com/trailofbits/rfc8785.py/.github/workflows/release.yml@refs/tags/v0.1.2".into(),
            issuer: GITHUB_ISSUER.into(),
            owner_id: "2314423".into(),
            repo_id: Some("768213997".into()),
            git_ref: "refs/tags/v0.1.2".into(),
            triggers: vec!["release".into()],
        }
    }

    /// The bundle signs a wheel that is not in the test data: verify it by the digest the bundle carries.
    fn workflow_digest() -> Artifact<'static> {
        let b = Bundle::from_json(WORKFLOW).unwrap();
        let SignatureContent::MessageSignature(m) = &b.content else { panic!("message signature") };
        Artifact::Digest(Sha256Hash::try_from(&m.message_digest.as_ref().unwrap().digest).unwrap().into())
    }

    fn check(policy: KeylessPolicy) -> Result<(), AppError> {
        KeylessVerifier::new(SIGSTORE_PRODUCTION_TRUSTED_ROOT, policy).unwrap().verify_artifact(workflow_digest(), &serde_json::from_str(WORKFLOW).unwrap())
    }

    #[test]
    fn a_real_workflow_signature_verifies_offline_when_every_pin_matches() {
        check(workflow_policy()).unwrap();
    }

    #[test]
    fn any_other_signer_is_refused() {
        type Change = Box<dyn Fn(&mut KeylessPolicy)>;
        let cases: Vec<(&str, Change)> = vec![
            ("repository", Box::new(|p| p.identity = p.identity.replace("/rfc8785.py/", "/rfc8785-fork.py/"))),
            ("owner", Box::new(|p| p.identity = p.identity.replace("/trailofbits/", "/attacker/"))),
            ("workflow file", Box::new(|p| p.identity = p.identity.replace("release.yml", "other.yml"))),
            ("branch", Box::new(|p| p.identity = p.identity.replace("refs/tags/v0.1.2", "refs/heads/main"))),
            ("issuer", Box::new(|p| p.issuer = "https://accounts.google.com".into())),
            ("owner id", Box::new(|p| p.owner_id = "1".into())),
            ("repository id", Box::new(|p| p.repo_id = Some("1".into()))),
            ("ref claim", Box::new(|p| p.git_ref = "refs/heads/main".into())),
            ("trigger", Box::new(|p| p.triggers = vec!["workflow_dispatch".into()])),
        ];
        for (what, change) in cases {
            let mut p = workflow_policy();
            change(&mut p);
            assert_eq!(check(p).unwrap_err().code, ErrorCode::Signature, "{what}");
        }
        assert!(check(KeylessPolicy::production()).is_err(), "the production policy only accepts the index workflow");
    }

    #[test]
    fn the_signature_covers_the_exact_bytes_and_a_person_is_not_a_workflow() {
        let bundle: serde_json::Value = serde_json::from_str(PERSON).unwrap();
        let v = KeylessVerifier::new(SIGSTORE_PRODUCTION_TRUSTED_ROOT, workflow_policy()).unwrap();
        // Signed by a person through GitHub sign-in: refused by a workflow policy, whatever the bytes.
        assert!(v.verify_bytes(PERSON_FILE, &bundle).is_err());
        // The cryptography alone, without the signer pins: the real bytes verify, one changed bit does not.
        let raw = Bundle::from_json(PERSON).unwrap();
        let any = VerificationPolicy::any_identity();
        assert!(v.verifier.verify(Artifact::from(PERSON_FILE), &raw, &any).is_ok());
        let mut changed = PERSON_FILE.to_vec();
        changed[0] ^= 1;
        assert!(v.verifier.verify(Artifact::from(&changed[..]), &raw, &any).is_err());
    }

    #[test]
    fn the_production_policy_pins_the_index_workflow_on_main() {
        let p = KeylessPolicy::production();
        assert!(p.identity.ends_with("/horizonmods6-index/.github/workflows/sign-index.yml@refs/heads/main"));
        assert_eq!((p.issuer.as_str(), p.owner_id.as_str(), p.git_ref.as_str()), (GITHUB_ISSUER, ORG_ID, "refs/heads/main"));
        assert_eq!(p.repo_id.as_deref(), Some("1501879070"), "the repository id is pinned");
        KeylessVerifier::embedded().unwrap();
    }
}
