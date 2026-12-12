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

pub const EMBEDDED: &[(&str, [u8; 32])] = &[(DEV_KEY_ID, DEV_PUBLIC_KEY)];
