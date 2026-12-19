// Keeps the release build from opening a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    hz_app_lib::run();
}
