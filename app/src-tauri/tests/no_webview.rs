//! Windows 10 may come without WebView2, and a cleaning tool or a failed update can break it.
#![cfg(windows)]

use std::process::Command;

#[test]
fn without_webview2_the_launcher_says_so_instead_of_vanishing() {
    let out = Command::new(env!("CARGO_BIN_EXE_hz-app"))
        // WebView2 is looked for here only
        .env("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER", std::env::temp_dir().join("no-webview2-here"))
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{said}");
    assert!(said.contains("WebView2") && said.contains("Setup"), "{said}");
}
