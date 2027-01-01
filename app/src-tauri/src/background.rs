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
/// A file in the data folder: the next start shows the window whatever its arguments say, and does not open the links in it.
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

/// The links among the arguments of a start, one a line.
pub fn links(args: impl Iterator<Item = String>) -> String {
    args.filter(|a| a.starts_with("horizon://")).collect::<Vec<_>>().join("\n")
}

/// The links this start is for. A restart after an update has the arguments of the start before it, whose links (`opened`) were
/// opened then: a sign-in link would fail the second time, and a mod link would take the person away from where they were.
pub fn links_at_start(opened: &str, mut current: Vec<String>, args: impl Iterator<Item = String>) -> Vec<String> {
    current.extend(links(args).lines().map(String::from));
    current.dedup();
    current.retain(|l| !opened.lines().any(|o| o == l));
    current
}

/// Answers with the links that were opened before the update this start comes from.
pub fn start(app: &App, backend: Arc<Backend>) -> String {
    // the Linux tray library is loaded at run time and panics when it is not installed
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tray(app))) {
        Ok(Ok(())) => TRAY.store(true, Ordering::Relaxed),
        _ => eprintln!("HorizonMods has no tray icon here, so closing the window quits it."),
    }
    // The window is made invisible (tauri.conf.json) so a hidden start never flashes it. A restart after an update carries the
    // same arguments, so the update leaves a note to show the window this once.
    let note = app.path().app_data_dir().map(|d| d.join(SHOW_ONCE)).ok();
    let opened = note.as_ref().and_then(|n| std::fs::read_to_string(n).ok()).unwrap_or_default();
    let updated = note.is_some_and(|n| std::fs::remove_file(n).is_ok());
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
    opened
}

/// Linux notification servers read the body as markup, and the text here is other people's: a link in a comment must stay text.
fn plain(body: String) -> String {
    if cfg!(target_os = "linux") { body.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;") } else { body }
}

/// An autostart entry keeps the path of the AppImage it was made for. Written again when another file is run, unless the
/// desktop itself has switched the entry off (`Hidden=true`).
#[cfg(target_os = "linux")]
pub fn follow_appimage(app: &App, appimage: &std::path::Path) {
    use tauri_plugin_autostart::ManagerExt;
    let Ok(config) = app.path().config_dir() else { return };
    let entry = config.join("autostart").join(format!("{}.desktop", app.package_info().name));
    let Ok(text) = std::fs::read_to_string(entry) else { return };
    if stale(&text, &appimage.to_string_lossy())
        && let Err(e) = app.autolaunch().enable()
    {
        eprintln!("Starting with the computer could not be moved to this AppImage: {e}");
    }
}

#[cfg(target_os = "linux")]
fn stale(entry: &str, appimage: &str) -> bool {
    !entry.contains(appimage) && !entry.lines().any(|l| l.trim() == "Hidden=true")
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    #[test]
    fn a_notification_body_is_text_and_an_autostart_entry_follows_the_appimage() {
        assert_eq!(super::plain("<a href=x>a & b</a>".into()), "&lt;a href=x&gt;a &amp; b&lt;/a&gt;");
        assert!(super::stale("Exec=/apps/HM-1.AppImage --hidden", "/apps/HM-2.AppImage"));
        assert!(!super::stale("Exec=/apps/HM-2.AppImage --hidden", "/apps/HM-2.AppImage"));
        assert!(!super::stale("Exec=/apps/HM-1.AppImage\nHidden=true", "/apps/HM-2.AppImage"));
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

#[cfg(test)]
mod link_tests {
    #[test]
    fn a_link_is_opened_at_its_own_start_and_not_again_after_an_update() {
        let args = || ["hz-app.exe", "horizon://mod/ann/one"].map(String::from).into_iter();
        let at = |opened: &str| super::links_at_start(opened, vec!["horizon://mod/ann/one".into()], args());
        assert_eq!(at(""), ["horizon://mod/ann/one"]);
        assert!(at(&super::links(args())).is_empty());
        assert_eq!(at("horizon://mod/ann/two"), ["horizon://mod/ann/one"], "the update did not come through and another link was opened since");
    }
}
