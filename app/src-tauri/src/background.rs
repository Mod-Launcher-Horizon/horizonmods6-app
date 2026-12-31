//! Running without the window: a tray icon to open or quit, and system notifications about new alerts. Only when the person
//! turned "Keep running in the background" on.

use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use std::time::Duration;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{App, Manager, Window, WindowEvent};
use tauri_plugin_notification::NotificationExt;

use crate::core::Backend;

/// The argument the system starts the launcher with: no window until asked for.
pub const HIDDEN: &str = "--hidden";
/// A file in the data folder: the next start shows the window whatever its arguments say.
pub const SHOW_ONCE: &str = "show-once";
const LOOK_EVERY: Duration = Duration::from_secs(5 * 60);

/// Set once the tray icon is there; without one, closing the window must not leave a program nobody can see.
static TRAY: AtomicBool = AtomicBool::new(false);

fn tray(app: &App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open HorizonMods", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let mut icon = TrayIconBuilder::with_id("main").tooltip("HorizonMods").menu(&Menu::with_items(app, &[&open, &quit])?).on_menu_event(|app, event| match event.id.as_ref() {
        "open" => crate::focus_main(app),
        "quit" => app.exit(0),
        _ => {}
    });
    if let Some(image) = app.default_window_icon() {
        icon = icon.icon(image.clone());
    }
    icon.build(app)?;
    Ok(())
}

pub fn start(app: &App, backend: Arc<Backend>) {
    // the Linux tray library is loaded at run time and panics when it is not installed
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tray(app))) {
        Ok(Ok(())) => TRAY.store(true, Ordering::Relaxed),
        _ => eprintln!("HorizonMods has no tray icon here, so closing the window quits it."),
    }
    // The window is made invisible (tauri.conf.json) so a hidden start never flashes it. A restart after an update carries the
    // same arguments, so the update leaves a note to show the window this once.
    let updated = app.path().app_data_dir().is_ok_and(|d| std::fs::remove_file(d.join(SHOW_ONCE)).is_ok());
    if updated || !(std::env::args().any(|a| a == HIDDEN) && stays(&backend)) {
        crate::focus_main(app.handle());
    }
    let handle = app.handle().clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(LOOK_EVERY);
            let watching = handle.get_webview_window("main").is_some_and(|w| w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false));
            if watching || !backend.settings_get().stored.background {
                continue;
            }
            for (title, body) in backend.background_news() {
                if let Err(e) = handle.notification().builder().title(title).body(body).show() {
                    eprintln!("A notification could not be shown: {e}");
                }
            }
        }
    });
}

fn stays(backend: &Backend) -> bool {
    TRAY.load(Ordering::Relaxed) && backend.settings_get().stored.background
}

pub fn on_window_event(window: &Window, event: &WindowEvent) {
    if let WindowEvent::CloseRequested { api, .. } = event
        && window.label() == "main"
        && window.try_state::<Arc<Backend>>().is_some_and(|b| stays(&b))
    {
        api.prevent_close();
        let _ = window.hide();
    }
}
