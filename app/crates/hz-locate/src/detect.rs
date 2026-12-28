//! Finds the game's files inside a folder by what they contain, so renamed files are still found.
use std::{fs, io::Read, path::{Path, PathBuf}};

/// ASCII bytes of the publisher name that the game's own executables carry (found even in a renamed file).
const EXE_MARKER: &[u8] = &[0x52, 0x6f, 0x63, 0x6b, 0x73, 0x74, 0x61, 0x72];
/// Anything smaller is a launcher or helper, not the game.
const MIN_EXE_BYTES: u64 = 50 << 20;
const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

fn has(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// Streams the file in chunks; the overlap keeps a marker that straddles two chunks findable.
fn file_contains(path: &Path, needle: &[u8]) -> bool {
    let Ok(mut f) = fs::File::open(path) else { return false };
    let mut buf = vec![0u8; 8 << 20];
    let mut keep = 0;
    loop {
        let Ok(n) = f.read(&mut buf[keep..]) else { return false };
        if n == 0 { return false }
        let end = keep + n;
        if has(&buf[..end], needle) { return true }
        keep = (needle.len() - 1).min(end);
        buf.copy_within(end - keep..end, 0);
    }
}

fn is_pe(path: &Path) -> bool {
    let mut head = [0u8; 2];
    fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && &head == b"MZ"
}

/// How sure it is that this file is the game (2 or more), and its size.
/// Evidence: it is big, it carries the publisher marker, a known name, or MicrosoftGame.Config names it.
fn score(path: &Path, known_names: &[&str], config: &str) -> Option<(u32, u64)> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    let size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if !name.ends_with(".exe") || size < MIN_EXE_BYTES || !is_pe(path) { return None }
    let mut score = 1;
    if known_names.iter().any(|k| k.eq_ignore_ascii_case(&name)) { score += 1 }
    if config.contains(&name) { score += 1 }
    if score < 2 && file_contains(path, EXE_MARKER) { score += 2 } // slow path: only for renamed files
    (score >= 2).then_some((score, size))
}

fn config_of(root: &Path) -> String {
    fs::read_to_string(root.join("MicrosoftGame.Config")).unwrap_or_default().to_lowercase()
}

/// The game executable in `root`: the best-scoring .exe that really is a Windows program.
pub fn find_exe(root: &Path, known_names: &[&str]) -> Option<PathBuf> {
    let config = config_of(root);
    let mut best: Option<((u32, u64), PathBuf)> = None;
    for e in fs::read_dir(root).ok()?.flatten() {
        let path = e.path();
        let Some(s) = score(&path, known_names, &config) else { continue };
        if best.as_ref().is_none_or(|(b, _)| s > *b) { best = Some((s, path)) }
    }
    best.map(|(_, p)| p)
}

/// The folders with the game under one of its known names, one or two levels below `root`. Links are not followed.
pub fn find_below(root: &Path, known_names: &[&str]) -> Vec<PathBuf> {
    let folders = |dir: &Path| -> Vec<PathBuf> { fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).take(500).collect() };
    // the name first: reading every program of a games folder would take long
    let game = |dir: &Path| known_names.iter().any(|n| dir.join(n).is_file()) && find_exe(dir, known_names).is_some();
    let mut found = Vec::new();
    for dir in folders(root) {
        if game(&dir) {
            found.push(dir);
        } else {
            found.extend(folders(&dir).into_iter().filter(|d| game(d)));
        }
    }
    found.sort();
    found
}

/// Whether one picked file is the game, by the same evidence.
pub fn is_game_exe(path: &Path, known_names: &[&str]) -> bool {
    score(path, known_names, &path.parent().map(config_of).unwrap_or_default()).is_some()
}

/// The game's icon when the exe carries none: the smallest square PNG between 96 and 256 px, judged by its header.
pub fn find_icon(root: &Path) -> Option<PathBuf> {
    let mut best: Option<(u32, PathBuf)> = None;
    for e in fs::read_dir(root).ok()?.flatten() {
        if let Some((w, h)) = png_size(&e.path()) && w == h && (96..=256).contains(&w) && best.as_ref().is_none_or(|(s, _)| w < *s) {
            best = Some((w, e.path()));
        }
    }
    best.map(|(_, p)| p)
}

/// Width and height from the PNG header, or None when the file is not a PNG.
fn png_size(path: &Path) -> Option<(u32, u32)> {
    let mut head = [0u8; 24];
    fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).ok()?;
    (head[..8] == PNG_MAGIC).then(|| (u32::from_be_bytes([head[16], head[17], head[18], head[19]]), u32::from_be_bytes([head[20], head[21], head[22], head[23]])))
}

/// The game banner: the biggest 16:9 PNG in `root`, judged by its header bytes, never by its name. Square icons never qualify.
pub fn find_hero(root: &Path) -> Option<PathBuf> {
    let mut best: Option<(u64, PathBuf)> = None;
    for e in fs::read_dir(root).ok()?.flatten() {
        let Some((w, h)) = png_size(&e.path()) else { continue };
        if w >= 1280 && h > 0 && (160..=190).contains(&(w * 100 / h)) && best.as_ref().is_none_or(|(a, _)| u64::from(w) * u64::from(h) > *a) { best = Some((u64::from(w) * u64::from(h), e.path())) }
    }
    best.map(|(_, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("hz-detect-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }
    fn exe(path: &Path, marker: bool) {
        let mut b = vec![0u8; (MIN_EXE_BYTES as usize) + 10];
        b[..2].copy_from_slice(b"MZ");
        if marker { let at = b.len() - 100; b[at..at + EXE_MARKER.len()].copy_from_slice(EXE_MARKER) }
        fs::write(path, b).unwrap();
    }
    fn png(path: &Path, w: u32, h: u32) {
        let mut b = PNG_MAGIC.to_vec();
        b.extend([0, 0, 0, 13, b'I', b'H', b'D', b'R']);
        b.extend(w.to_be_bytes());
        b.extend(h.to_be_bytes());
        fs::write(path, b).unwrap();
    }

    #[test]
    fn a_renamed_exe_is_found_by_its_bytes() {
        let d = dir("exe");
        exe(&d.join("my_game_renamed.exe"), true);
        exe(&d.join("other.exe"), false);
        assert_eq!(find_exe(&d, &["game_scarlett_master.exe"]).unwrap().file_name().unwrap(), "my_game_renamed.exe");
    }

    #[test]
    fn a_picked_file_needs_the_same_evidence_as_a_folder() {
        let d = dir("picked");
        exe(&d.join("renamed.exe"), true);
        exe(&d.join("other.exe"), false);
        fs::write(d.join("setup.exe"), b"MZ small").unwrap();
        assert!(is_game_exe(&d.join("renamed.exe"), &["game.exe"]));
        assert!(!is_game_exe(&d.join("other.exe"), &["game.exe"]) && !is_game_exe(&d.join("setup.exe"), &["game.exe"]));
        assert!(is_game_exe(&d.join("other.exe"), &["OTHER.exe"]));
    }

    #[test]
    fn the_known_name_is_enough_and_unrelated_exes_are_skipped() {
        let d = dir("known");
        exe(&d.join("Game_Scarlett_Master.EXE"), false);
        assert!(find_exe(&d, &["game_scarlett_master.exe"]).is_some());
        let e = dir("none");
        exe(&e.join("helper.exe"), false);
        fs::write(e.join("tiny.exe"), b"MZ").unwrap();
        assert!(find_exe(&e, &["game_scarlett_master.exe"]).is_none());
    }

    #[test]
    fn the_banner_is_the_biggest_wide_png_whatever_its_name() {
        let d = dir("hero");
        png(&d.join("a_logo.png"), 480, 480);
        png(&d.join("some_name.png"), 3840, 2160);
        png(&d.join("smaller.png"), 1920, 1080);
        fs::write(d.join("fake.png"), b"not a png at all, just text bytes").unwrap();
        assert_eq!(find_hero(&d).unwrap().file_name().unwrap(), "some_name.png");
        assert!(find_hero(&dir("empty")).is_none());
    }

    #[test]
    fn the_icon_is_the_smallest_square_png_in_range() {
        let d = dir("icon");
        png(&d.join("tiny.png"), 44, 44);
        png(&d.join("a.png"), 150, 150);
        png(&d.join("b.png"), 100, 100);
        png(&d.join("big.png"), 480, 480);
        png(&d.join("wide.png"), 1920, 1080);
        assert_eq!(find_icon(&d).unwrap().file_name().unwrap(), "b.png");
        assert!(find_icon(&dir("noicon")).is_none());
    }

    #[test]
    fn marker_straddling_two_chunks_is_still_found() {
        let d = dir("straddle");
        let p = d.join("big.bin");
        let mut b = vec![0u8; (8 << 20) + 64];
        let at = (8 << 20) - 3;
        b[at..at + EXE_MARKER.len()].copy_from_slice(EXE_MARKER);
        fs::write(&p, b).unwrap();
        assert!(file_contains(&p, EXE_MARKER));
    }
}
