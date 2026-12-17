//! Sigstore's trusted root (its certificate authorities' and transparency logs' public keys), kept current through
//! Sigstore's TUF repository. TUF metadata is signed by Sigstore's offline root keys and checks rollback and expiry, so
//! neither the network nor the HorizonMods gateway can slip in another certificate authority. The root built into the
//! app (`sigstore-trust-root`) is the starting point and the last resort.
use hz_kernel::{AppError, ErrorCode};
use sigstore_trust_root::{TrustedRoot, TufConfig};
use std::path::Path;
use std::time::Duration;

/// A fetch never waits longer than this.
pub const TIMEOUT: Duration = Duration::from_secs(20);

fn err(msg: &str, e: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorCode::Io, msg).with("error", e)
}

/// The current trusted root: fetched through TUF into `cache_dir`, or with `offline`, read from that cache only.
/// Runs on its own thread with its own small runtime, so it can be called from anywhere, async code included.
pub fn fetch(cache_dir: &Path, offline: bool) -> Result<TrustedRoot, AppError> {
    let dir = cache_dir.to_path_buf();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| err("could not start the trust root refresh", e))?;
        let mut config = TufConfig::production().with_cache_dir(dir);
        if offline {
            config = config.offline();
        }
        rt.block_on(async { tokio::time::timeout(TIMEOUT, TrustedRoot::from_tuf(config)).await })
            .map_err(|_| AppError::new(ErrorCode::Io, "Sigstore's trust root could not be refreshed in time"))?
            .map_err(|e| err("Sigstore's trust root could not be refreshed", e))
    })
    .join()
    .map_err(|_| AppError::new(ErrorCode::Internal, "the trust root refresh stopped unexpectedly"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_cache_offline_is_an_error_not_a_hang() {
        let dir = tempfile::tempdir().unwrap();
        assert!(fetch(&dir.path().join("none"), true).is_err());
    }

    /// Needs the network: `cargo test -p hz-index --features tuf -- --ignored`.
    #[test]
    #[ignore]
    fn fetches_the_production_root_and_reads_it_back_offline() {
        let dir = tempfile::tempdir().unwrap();
        let online = fetch(dir.path(), false).unwrap();
        assert!(!online.certificate_authorities.is_empty() && !online.tlogs.is_empty());
        fetch(dir.path(), true).unwrap();
    }
}
