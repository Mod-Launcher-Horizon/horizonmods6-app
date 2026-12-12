use std::path::PathBuf;

fn main() {
    // The signed installer produced by `tauri build` is embedded. Without HZ_PAYLOAD_PATH (plain `cargo build`/CI) an empty stand-in is used.
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("payload.exe");
    match std::env::var("HZ_PAYLOAD_PATH") {
        Ok(p) => {
            std::fs::copy(&p, &out).unwrap_or_else(|e| panic!("cannot read payload {p}: {e}"));
            println!("cargo:rerun-if-changed={p}");
        }
        Err(_) => std::fs::write(&out, []).unwrap(),
    }
    println!("cargo:rerun-if-env-changed=HZ_PAYLOAD_PATH");
    println!("cargo:rerun-if-changed=ui");
    println!("cargo:rerun-if-changed=icons");
    tauri_build::build();
}
