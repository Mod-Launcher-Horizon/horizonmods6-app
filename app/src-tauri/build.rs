fn main() {
    dev_index_key();
    plugin_loader();
    // generate_context! needs frontendDist to exist; keep `cargo build`/`cargo test` working before the UI is built.
    let dist = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/dist");
    if let Err(e) = std::fs::create_dir_all(&dist) {
        println!("cargo:warning=could not create {}: {e}", dist.display());
    }
    // The window/exe icon is embedded at build time; rebuild when it changes.
    println!("cargo:rerun-if-changed=icons");
    println!("cargo:rerun-if-changed=tauri.conf.json");
    tauri_build::build();
}

/// Anyone can sign a mod index with the development key, so a release that trusts it must never be the real launcher: it
/// compiles only under an identifier of the SDK, which the SDK passes in TAURI_CONFIG.
fn dev_index_key() {
    println!("cargo:rerun-if-env-changed=TAURI_CONFIG");
    if std::env::var_os("CARGO_FEATURE_DEV_INDEX_KEY").is_none() || std::env::var("PROFILE").is_ok_and(|p| p != "release") {
        return;
    }
    let config: serde_json::Value = std::env::var("TAURI_CONFIG").ok().and_then(|c| serde_json::from_str(&c).ok()).unwrap_or_default();
    assert!(
        config["identifier"].as_str().is_some_and(|i| i.starts_with("app.horizonmods.sdk.")),
        "the feature dev-index-key is only for the SDK's test launchers (identifier app.horizonmods.sdk.*)"
    );
}

/// Builds the plugin loader (`hz-loader`, an xinput1_4.dll) into OUT_DIR so the app can carry it inside its own exe.
/// Only Windows games need it; on other systems an empty file stands in and plugins are reported as unavailable.
fn plugin_loader() {
    use std::path::PathBuf;
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let dll = out.join("xinput1_4.dll");
    println!("cargo:rerun-if-changed=../crates/hz-loader");
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os != "windows") {
        std::fs::write(&dll, []).expect("write the empty loader");
        return;
    }
    let target = out.join("loader-target");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let ok = std::process::Command::new(cargo)
        .args(["build", "-p", "hz-loader", "--release", "--manifest-path", concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml"), "--target-dir"])
        .arg(&target)
        // a lint run (clippy) of the app must not lint or skip the loader build
        .env_remove("RUSTC_WORKSPACE_WRAPPER")
        .status()
        .is_ok_and(|s| s.success());
    let built = target.join("release").join("xinput1_4.dll");
    if ok && std::fs::copy(&built, &dll).is_ok() {
        return;
    }
    assert!(std::env::var("PROFILE").is_ok_and(|p| p != "release"), "the plugin loader (hz-loader) did not build");
    println!("cargo:warning=hz-loader did not build; this debug build cannot load plugins");
    std::fs::write(&dll, []).expect("write the empty loader");
}
