//! Atlas: the signed table of known GTA VI builds. Verification, build matching and offline cache.
pub mod build;
pub mod cache;
pub mod canon;
pub mod keys;
pub mod model;
pub mod verify;

pub use build::{Compat, compare_builds, identify};
pub use cache::{CachedAtlas, Freshness, STALE_AFTER_SECS, load, store};
pub use model::{Atlas, AtlasBuild, Deploy};
pub use verify::Verifier;
