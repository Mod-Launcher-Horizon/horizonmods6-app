//! The DLLs the setup program names in its import table are loaded before `main` runs, so where they may come from has to be
//! written into the program file itself.
#![cfg(all(windows, target_env = "msvc"))]

const LOAD_LIBRARY_SEARCH_SYSTEM32: u16 = 0x800;

#[test]
fn imported_dlls_come_from_system32_only() {
    let exe = std::fs::read(env!("CARGO_BIN_EXE_hz-setup")).unwrap();
    let u16_at = |at: usize| u16::from_le_bytes(exe[at..at + 2].try_into().unwrap());
    let u32_at = |at: usize| u32::from_le_bytes(exe[at..at + 4].try_into().unwrap()) as usize;
    let pe = u32_at(0x3c);
    let (sections, optional) = (usize::from(u16_at(pe + 6)), pe + 24);
    let config = u32_at(optional + 112 + 10 * 8); // the load configuration, entry 10 of a 64-bit program
    let table = optional + usize::from(u16_at(pe + 20));
    let at = (0..sections)
        .map(|i| table + i * 40)
        .find_map(|s| (config >= u32_at(s + 12) && config < u32_at(s + 12) + u32_at(s + 8)).then(|| config - u32_at(s + 12) + u32_at(s + 20)))
        .expect("the program has a load configuration");
    assert_eq!(u16_at(at + 78), LOAD_LIBRARY_SEARCH_SYSTEM32);
}
