//! Windows 10 may come without WebView2, which the setup window needs.
#![cfg(windows)]

use std::process::Command;

#[test]
fn without_webview2_the_installer_inside_is_run_instead_of_the_window() {
    let out = Command::new(env!("CARGO_BIN_EXE_hz-setup"))
        // WebView2 is looked for here only
        .env("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER", std::env::temp_dir().join("no-webview2-here"))
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    // a plain build has no installer inside, and says so where a real one starts it
    assert_eq!(out.status.code(), Some(1), "{said}");
    assert!(said.contains("without the installer inside"), "{said}");
}
