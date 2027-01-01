//! How long and how deep a path inside a pack may be.

/// Bytes in an entry's path, and how many folders deep it may be: the server's limits (`PACK_LIMITS` in the gateway's intake.ts) and
/// those of the index checks. Without one, a path of a thousand folders ends the launcher: folders are gone through one inside the other.
pub const PATH_BYTES: usize = 1024;
pub const PATH_FOLDERS: usize = 64;

/// What is wrong with the length or the depth of an entry's path, ready to show.
pub fn path_too_long(path: &str) -> Option<String> {
    let too = path.len() > PATH_BYTES || path.matches('/').count() > PATH_FOLDERS;
    too.then(|| format!("a path in the pack is longer than {PATH_BYTES} bytes or more than {PATH_FOLDERS} folders deep: {}", path.chars().take(80).collect::<String>()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limits_are_counted_as_the_server_counts_them() {
        assert_eq!(path_too_long(&format!("{}f", "d/".repeat(64))), None);
        assert!(path_too_long(&format!("{}f", "d/".repeat(65))).is_some());
        assert_eq!(path_too_long(&"\u{e9}".repeat(512)), None);
        assert!(path_too_long(&"\u{e9}".repeat(513)).is_some_and(|m| m.chars().count() < 200), "bytes, not letters");
    }
}
