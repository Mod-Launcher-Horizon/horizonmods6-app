//! Public keys the app trusts, by key id.

/// DEV KEY: its private seed is public (see tests), so anything signed with it proves nothing.
/// It exists so development builds and tests can run end to end; release builds must ship
/// only production keys and drop this entry.
pub const DEV_KEY_ID: &str = "dev-2026";
// Seed: 32 bytes of 0x44.
pub const DEV_PUBLIC_KEY: [u8; 32] = [
    215, 89, 121, 59, 188, 19, 162, 129, 154, 130, 124, 118, 173, 182, 251, 168, 164, 154, 238, 0, 127, 73, 242, 208, 153, 45, 153, 184,
    37, 173, 44, 72,
];

/// Production Atlas key (private half lives only as a Cloudflare secret on the gateway).
pub const PROD_KEY_ID: &str = "prod-1";
pub const PROD_PUBLIC_KEY: [u8; 32] = [181, 33, 194, 223, 181, 85, 82, 144, 213, 58, 230, 196, 148, 242, 71, 12, 87, 236, 156, 105, 237, 237, 6, 164, 32, 129, 11, 104, 139, 113, 199, 39];

/// Debug builds and tests also trust the dev key; release builds trust production keys only.
#[cfg(debug_assertions)]
pub const EMBEDDED: &[(&str, [u8; 32])] = &[(DEV_KEY_ID, DEV_PUBLIC_KEY), (PROD_KEY_ID, PROD_PUBLIC_KEY)];
#[cfg(not(debug_assertions))]
pub const EMBEDDED: &[(&str, [u8; 32])] = &[(PROD_KEY_ID, PROD_PUBLIC_KEY)];
