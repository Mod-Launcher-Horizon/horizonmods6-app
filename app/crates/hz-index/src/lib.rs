//! The signed mod index: which releases moderators approved, their hashes, and what was revoked.
//! Signed by the index workflow with keys that are separate from the Atlas keys; see index-signing in the release docs.
pub mod cache;
pub mod files;
pub mod keyless;
pub mod keys;
pub mod model;
pub mod time;
#[cfg(feature = "tuf")]
pub mod trust;
pub mod verify;

pub use cache::{CachedIndex, IndexCache, IndexState, STALE_AFTER_SECS, load, store};
pub use files::{FileMismatch, check_files, check_release, list_sha256};
pub use model::{Archive, FileHash, FileList, Index, IndexMod, Release, Revocation};
pub use keyless::{KeylessPolicy, KeylessVerifier};
pub use verify::IndexVerifier;
