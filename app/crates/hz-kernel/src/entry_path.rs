//! How long and how deep a path inside a pack may be.

/// Bytes in an entry's path, and how many folders deep it may be: the server's limits (`PACK_LIMITS` in the gateway's intake.ts) and
/// those of the index checks. Without one, a path of a thousand folders ends the launcher: folders are gone through one inside the other.
pub const PATH_BYTES: usize = 1024;
pub const PATH_FOLDERS: usize = 64;

/// How long one name in a path may be, which is what a disk can store: letters as Windows counts them (UTF-16), bytes on Linux.
pub const NAME_UNITS: usize = 255;

/// A file or folder name in this path that no disk can store, ready to show. Also asked about where a file is installed to.
pub fn name_too_long(path: &str) -> Option<String> {
    let units = |n: &str| if cfg!(windows) { n.encode_utf16().count() } else { n.len() };
    let name = path.split('/').find(|n| units(n) > NAME_UNITS)?;
    Some(format!("a file or folder name in the pack is longer than {NAME_UNITS} letters, which can't be stored: {}…", name.chars().take(80).collect::<String>()))
}

/// What is wrong with the length or the depth of an entry's path, ready to show.
pub fn path_too_long(path: &str) -> Option<String> {
    let too = path.len() > PATH_BYTES || path.matches('/').count() > PATH_FOLDERS;
    too.then(|| format!("a path in the pack is longer than {PATH_BYTES} bytes or more than {PATH_FOLDERS} folders deep: {}", path.chars().take(80).collect::<String>())).or_else(|| name_too_long(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limits_are_counted_as_the_server_counts_them() {
        assert_eq!(path_too_long(&format!("{}f", "d/".repeat(64))), None);
        assert!(path_too_long(&format!("{}f", "d/".repeat(65))).is_some());
        let folders = format!("{}/", "\u{e9}".repeat(127)).repeat(4); // 1020 bytes
        assert_eq!(path_too_long(&format!("{folders}\u{e9}\u{e9}")), None);
        assert!(path_too_long(&format!("{folders}\u{e9}\u{e9}f")).is_some_and(|m| m.chars().count() < 200), "bytes, not letters");
    }

    #[test]
    fn a_name_no_disk_can_store_is_refused_wherever_it_is_in_the_path() {
        let n = |len: usize| "n".repeat(len);
        for path in [n(255), format!("{}/{}/", n(255), n(255))] {
            assert_eq!(name_too_long(&path), None);
        }
        for path in [n(256), format!("a/{}/f.txt", n(256)), format!("{}/f.txt", "\u{1f600}".repeat(128))] {
            assert!(path_too_long(&path).is_some_and(|m| m.contains("255 letters") && m.chars().count() < 200), "{path}");
        }
        assert_eq!(name_too_long(&"\u{5b57}".repeat(200)).is_some(), cfg!(not(windows)), "600 bytes, 200 letters");
    }
}
