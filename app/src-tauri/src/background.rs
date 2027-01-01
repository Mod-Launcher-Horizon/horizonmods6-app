//! Running without the window: a tray icon to open or quit, and system notifications about new alerts. Only when the person
//! turned "Keep running in the background" on.

use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
use std::time::Duration;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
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
    let mut icon = TrayIconBuilder::with_id("main").tooltip("HorizonMods").menu(&Menu::with_items(app, &[&open, &quit])?).show_menu_on_left_click(false).on_tray_icon_event(|tray, event| {
        // a click opens the window, the other button the menu; Linux sends no click events and always shows the menu
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
            crate::focus_main(tray.app_handle());
        }
    }).on_menu_event(|app, event| match event.id.as_ref() {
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
                if let Err(e) = handle.notification().builder().title(title).body(plain(body)).show() {
                    eprintln!("A notification could not be shown: {e}");
                }
            }
        }
    });
}

/// Linux notification servers read the body as markup, and the text here is other people's: a link in a comment must stay text.
fn plain(body: String) -> String {
    if cfg!(target_os = "linux") { body.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;") } else { body }
}

/// An autostart entry keeps the path of the program it was made for. Written again when another file is run, unless the
/// desktop itself has switched the entry off (`Hidden=true`).
#[cfg(target_os = "linux")]
pub fn follow_program(app: &App, program: &std::path::Path) {
    use tauri_plugin_autostart::ManagerExt;
    let Ok(config) = app.path().config_dir() else { return };
    let entry = config.join("autostart").join(format!("{}.desktop", app.package_info().name));
    let Ok(text) = std::fs::read_to_string(entry) else { return };
    if stale(&text, &program.to_string_lossy())
        && let Err(e) = app.autolaunch().enable()
    {
        eprintln!("Starting with the computer could not be moved to this HorizonMods: {e}");
    }
}

/// The start of a .deb or .rpm. What an AppImage used before wrote into the home folder wins over the entries of the package:
/// the computer would still start that file, and links would open it, also once it is old or deleted.
#[cfg(target_os = "linux")]
pub fn take_over_from_appimage(app: &App) {
    use tauri_plugin_deep_link::DeepLinkExt;
    if let Ok(program) = std::env::current_exe() {
        follow_program(app, &program);
    }
    if app.path().data_dir().is_ok_and(|d| crate::menu::holds_links(&d))
        && let Err(e) = app.deep_link().unregister("horizon")
    {
        eprintln!("horizon:// links could not be taken over from the AppImage: {e}");
    }
}

#[cfg(target_os = "linux")]
fn stale(entry: &str, program: &str) -> bool {
    !entry.contains(program) && !entry.lines().any(|l| l.trim() == "Hidden=true")
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[test]
    fn a_notification_body_is_text_and_an_autostart_entry_follows_the_appimage() {
        assert_eq!(super::plain("<a href=x>a & b</a>".into()), "&lt;a href=x&gt;a &amp; b&lt;/a&gt;");
        assert!(super::stale("Exec=/apps/HM-1.AppImage --hidden", "/apps/HM-2.AppImage"));
        assert!(!super::stale("Exec=/apps/HM-2.AppImage --hidden", "/apps/HM-2.AppImage"));
        assert!(!super::stale("Exec=/apps/HM-1.AppImage\nHidden=true", "/apps/HM-2.AppImage"));
        assert!(super::stale("Exec=/apps/HM-1.AppImage --hidden", "/usr/bin/hz-app"), "a .deb after an AppImage");
    }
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
