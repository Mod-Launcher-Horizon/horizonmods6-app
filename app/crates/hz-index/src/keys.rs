//! Public keys that sign the mod index, by key id. A separate table from the Atlas keys: an Atlas key can never sign an
//! index and the other way round (the payload's `kind` field separates them as well).

/// DEV KEY: its private seed is public (32 bytes of 0x49, see tests), so an index signed with it proves nothing. Debug
/// builds, tests and the maintainers' SDK (feature `dev-index-key`) trust it so the flow can run end to end.
pub const DEV_KEY_ID: &str = "dev-index-1";
pub const DEV_PUBLIC_KEY: [u8; 32] = [
    119, 44, 138, 68, 43, 125, 176, 110, 22, 108, 251, 193, 204, 188, 188, 222, 111, 62, 186, 118, 164, 233, 142, 243, 255, 197, 25, 80, 34,
    55, 214, 239,
];

/// Debug builds and tests trust the dev key. Release builds trust only production index keys, which an admin generates
/// offline (index-signing §2) and adds here as ("index-1", [..]), then ("index-2", [..]) for the next rotation. Until then
/// the table is empty. `hz-app` refuses to compile a release that trusts the dev key under the launcher's own identifier.
#[cfg(any(debug_assertions, feature = "dev-index-key"))]
pub const EMBEDDED: &[(&str, [u8; 32])] = &[(DEV_KEY_ID, DEV_PUBLIC_KEY)];
#[cfg(not(any(debug_assertions, feature = "dev-index-key")))]
pub const EMBEDDED: &[(&str, [u8; 32])] = &[];
