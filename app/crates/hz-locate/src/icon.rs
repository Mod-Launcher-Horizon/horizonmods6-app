//! The game's own icon, read from its executable and returned as PNG bytes.
use std::path::Path;

/// PNG bytes of the executable's icon (up to 64x64), or `None` when it has none or the platform cannot read it.
pub fn exe_icon_png(exe: &Path) -> Option<Vec<u8>> {
    let (w, h, rgba) = read_rgba(exe)?;
    Some(encode_png(w, h, &rgba))
}

#[cfg(windows)]
fn read_rgba(exe: &Path) -> Option<(u32, u32, Vec<u8>)> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Graphics::Gdi::{BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, ReleaseDC};
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO, PrivateExtractIconsW};

    const SIZE: i32 = 64;
    let mut wide = [0u16; 260];
    let src: Vec<u16> = exe.as_os_str().encode_wide().collect();
    if src.is_empty() || src.len() >= wide.len() - 1 {
        return None;
    }
    wide[..src.len()].copy_from_slice(&src);
    let mut icons = [HICON::default()];
    // SAFETY: `wide` is NUL-terminated and `icons` has room for the one icon we ask for.
    let got = unsafe { PrivateExtractIconsW(&wide, 0, SIZE, SIZE, Some(&mut icons), None, 0) };
    if got == 0 || got == u32::MAX || icons[0].is_invalid() {
        return None;
    }
    // SAFETY: the icon handle is valid until DestroyIcon below; every GDI object we create is released on all paths.
    unsafe {
        let mut info = ICONINFO::default();
        let mut out = None;
        if GetIconInfo(icons[0], &mut info).is_ok() {
            let mut bmi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: SIZE, biHeight: -SIZE, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
            let mut px = vec![0u8; (SIZE * SIZE * 4) as usize];
            let dc = GetDC(None);
            let lines = GetDIBits(dc, info.hbmColor, 0, SIZE as u32, Some(px.as_mut_ptr().cast()), &mut bmi, DIB_RGB_COLORS);
            ReleaseDC(None, dc);
            if lines > 0 {
                for p in px.as_chunks_mut::<4>().0 {
                    p.swap(0, 2); // BGRA -> RGBA
                }
                if px.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
                    px.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255); // legacy icon without alpha
                }
                out = Some((SIZE as u32, SIZE as u32, px));
            }
            let _ = DeleteObject(info.hbmColor.into());
            let _ = DeleteObject(info.hbmMask.into());
        }
        let _ = DestroyIcon(icons[0]);
        out
    }
}

#[cfg(not(windows))]
fn read_rgba(_exe: &Path) -> Option<(u32, u32, Vec<u8>)> {
    None // shortcut: Windows-only, the product is a Windows launcher; add icns/ELF readers if ever ported
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
    out.extend((body.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend(kind);
    out.extend(body);
    let crc = crc32(&out[start..]);
    out.extend(crc.to_be_bytes());
}

/// Minimal PNG writer: 8-bit RGBA, no filtering, stored (uncompressed) deflate blocks.
fn encode_png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut raw = Vec::with_capacity((w as usize * 4 + 1) * h as usize);
    for row in rgba.chunks_exact(w as usize * 4) {
        raw.push(0);
        raw.extend(row);
    }
    let mut z = vec![0x78, 0x01];
    let mut blocks = raw.chunks(65_535).peekable();
    while let Some(b) = blocks.next() {
        z.push(u8::from(blocks.peek().is_none()));
        z.extend((b.len() as u16).to_le_bytes());
        z.extend((!(b.len() as u16)).to_le_bytes());
        z.extend(b);
    }
    let (mut a, mut s) = (1u32, 0u32);
    for &b in &raw {
        a = (a + u32::from(b)) % 65_521;
        s = (s + a) % 65_521;
    }
    z.extend(((s << 16) | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend(w.to_be_bytes());
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_has_signature_and_known_crc() {
        let png = encode_png(1, 1, &[255, 0, 0, 255]);
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(crc32(b"IEND"), 0xAE42_6082);
        assert!(png.ends_with(&[0xAE, 0x42, 0x60, 0x82]));
    }

    #[cfg(windows)]
    #[test]
    fn reads_the_icon_of_a_real_exe() {
        let png = exe_icon_png(Path::new(r"C:\Windows\System32\notepad.exe")).expect("notepad has an icon");
        assert!(png.len() > 100);
        assert!(exe_icon_png(Path::new(r"C:\definitely\missing.exe")).is_none());
    }
}
