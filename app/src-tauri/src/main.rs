// Keeps the release build from opening a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // the Windows uninstaller asks for this: no window, only the exit code
    if std::env::args().nth(1).as_deref() == Some("--reset-to-stock") {
        std::process::exit(hz_app_lib::reset_to_stock());
    }
    // and, before that, to keep the saves
    if std::env::args().nth(1).as_deref() == Some("--export-saves") {
        std::process::exit(hz_app_lib::export_saves(&std::env::args().nth(2).unwrap_or_default()));
    }
    hz_app_lib::run();
}
