//! HorizonMods desktop shell. `core` holds all logic; this file only wires Tauri (window, plugins, events).
mod background;
mod commands;
pub mod core;
mod error;
#[cfg(target_os = "linux")]
mod menu;

use core::{Backend, Deps, Notifier, deeplink};
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_deep_link::DeepLinkExt;
use tauri_plugin_dialog::DialogExt;

// The development key is public. It may be trusted only through the feature that build.rs guards, never by a release that
// switched it on in hz-index directly.
const _: () = assert!(cfg!(debug_assertions) || cfg!(feature = "dev-index-key") || hz_index::keys::EMBEDDED.is_empty());

/// The page a `horizon://` link asked for when the app was started by that link: the window is not listening yet, so the page asks for it once it is.
pub struct PendingLink(pub std::sync::Mutex<Option<deeplink::DeepLink>>);

struct TauriNotifier(AppHandle);

impl Notifier for TauriNotifier {
    fn emit(&self, event: &str, payload: Value) {
        // A closed window has nobody to tell, so a failed emit is not an error.
        let _ = self.0.emit(&format!("hz://{event}"), payload);
    }
}

fn focus_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

/// A `horizon://` link brings the window forward and tells the UI what it asked for. Nothing is installed from here.
fn handle_link(app: &AppHandle, raw: &str) {
    focus_main(app);
    match deeplink::parse(raw) {
        // The one-time code is for the backend only, so it never reaches the page.
        Ok(deeplink::DeepLink::Auth { code, state }) => {
            if let Some(b) = app.try_state::<Arc<Backend>>() {
                let b = Arc::clone(&b);
                std::thread::spawn(move || {
                    if let Err(e) = b.account_complete_sign_in(&code, &state) {
                        b.notice("deeplink", &error::user_message(&e));
                    }
                });
            }
        }
        Ok(link) => {
            let _ = app.emit("hz://deeplink", link);
        }
        Err(e) => {
            if let Some(b) = app.try_state::<Arc<Backend>>() {
                b.notice("deeplink", &error::user_message(&e));
            }
        }
    }
}

/// Whether a page is the app's own: Tauri serves it as `tauri://localhost` (macOS, Linux) or `http(s)://tauri.localhost`
/// (Windows), and a development build from the dev server (`devUrl`).
fn own_page(url: &tauri::Url, dev: Option<&tauri::Url>) -> bool {
    let own = match url.scheme() {
        "tauri" => url.host_str() == Some("localhost"),
        "http" | "https" => url.host_str() == Some("tauri.localhost") && url.port().is_none(),
        _ => false,
    };
    own || (cfg!(debug_assertions) && dev.is_some_and(|d| d.scheme() == url.scheme() && d.host_str() == url.host_str() && d.port_or_known_default() == url.port_or_known_default()))
}

/// The window only ever shows the app's own pages: a link, a redirect or injected markup can't load another site in it, where
/// it would sit next to the app's commands. Outside addresses open in the browser through `hz_system_open_url`.
fn navigation_guard<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri::plugin::Builder::new("navigation-guard").on_navigation(|webview, url| own_page(url, webview.config().build.dev_url.as_ref())).build()
}

/// Says why the app cannot start, then ends it. Without this it would vanish: a Windows release build has no console.
fn could_not_start(app: &AppHandle, root: &std::path::Path, why: &str) {
    eprintln!("HorizonMods could not start: {why}");
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
    let text = format!("{why}\n\nHorizonMods keeps its data in {}. Check that the folder can be written to and that the disk is not full, then start HorizonMods again. Your game was not changed.", root.display());
    let handle = app.clone();
    app.dialog().message(text).title("HorizonMods could not start").kind(tauri_plugin_dialog::MessageDialogKind::Error).show(move |_| handle.exit(1));
}

/// The app's data folder, for a start without a window. The same one Tauri gives (`app_data_dir`).
fn data_root() -> Option<std::path::PathBuf> {
    let set = |name: &str| std::env::var_os(name).map(std::path::PathBuf::from).filter(|p| p.is_absolute());
    let base = if cfg!(windows) { set("APPDATA") } else { set("XDG_DATA_HOME").or_else(|| Some(set("HOME")?.join(".local/share"))) };
    Some(base?.join("app.horizonmods.launcher"))
}

/// Without WebView2 there is no window, and no dialog of the app either.
const NO_WEBVIEW: &str = "Its window needs Microsoft Edge WebView2, a part of Windows that is missing or damaged on this PC.\n\nRun HorizonMods Setup again, which installs it, or get the \"Evergreen\" runtime from https://developer.microsoft.com/microsoft-edge/webview2 and start HorizonMods again. Your game and your mods were not changed.";

/// Says why there is no window, then ends the app.
fn no_window(why: &str) -> ! {
    eprintln!("HorizonMods could not start: {why}");
    #[cfg(all(windows, not(debug_assertions)))]
    {
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
        use windows::core::{HSTRING, w};
        // SAFETY: both strings end with a zero and live until the call returns.
        unsafe { MessageBoxW(None, &HSTRING::from(why), w!("HorizonMods could not start"), MB_ICONERROR) };
    }
    std::process::exit(1)
}

/// Set once the window is there. Tauri panics when it can't be made, and a Windows release build has no console to say so.
static WINDOW: AtomicBool = AtomicBool::new(false);

struct Silent;
impl core::Notifier for Silent {
    fn emit(&self, _: &str, _: serde_json::Value) {}
}

/// Takes every mod file out of the game, for the uninstaller. 0: the game is stock (or was never changed). 1: it did not
/// work, for example because the game is running. 2: some files are still there; the app says which.
pub fn reset_to_stock() -> i32 {
    match data_root() {
        Some(root) if root.join("state").is_dir() => reset_in(&root),
        _ => 0,
    }
}

fn reset_in(root: &std::path::Path) -> i32 {
    let done = Deps::system(Arc::new(Silent)).and_then(|d| Backend::open(root, d)).and_then(|b| {
        b.game_status(); // finds the game, so a running one is noticed whatever its program is called
        b.reset_to_stock()
    });
    match done {
        Ok(left) if left.is_empty() => 0,
        Ok(left) => {
            eprintln!("{}", left.join("\n"));
            2
        }
        Err(e) => {
            eprintln!("{}", error::user_message(&e));
            1
        }
    }
}

/// Writes the saves and their copies under `to`, for the Windows uninstaller. 0: done, or there was nothing to write.
pub fn export_saves(to: &str) -> i32 {
    let Some(root) = data_root().filter(|r| r.join("state").is_dir()) else { return 0 };
    let done = Deps::system(Arc::new(Silent)).and_then(|d| Backend::open(&root, d)).and_then(|b| {
        let s = b.saves_get()?;
        if s.dir.is_empty() && s.snapshots.is_empty() { Ok(()) } else { b.saves_export(to).map(drop) }
    });
    match done {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{}", error::user_message(&e));
            1
        }
    }
}

pub fn run() {
    if cfg!(windows) && tauri::webview_version().is_err() {
        no_window(NO_WEBVIEW);
    }
    let print = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        print(panic);
        if !WINDOW.load(Ordering::Relaxed) {
            no_window(&format!("Its window could not be opened ({}).\n\n{}", panic.payload_as_str().unwrap_or("no reason given"), if cfg!(windows) { NO_WEBVIEW } else { "" }));
        }
    }));
    let result = tauri::Builder::default()
        // Must be first: a second launch (also the one a horizon:// link starts) hands over its arguments and exits.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
                    focus_main(app);
            argv.iter().filter(|a| a.starts_with("horizon://")).for_each(|a| handle_link(app, a));
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_autostart::Builder::new().arg(background::HIDDEN).build())
        .on_window_event(background::on_window_event)
        .plugin(navigation_guard())
        .setup(|app| {
            WINDOW.store(true, Ordering::Relaxed);
            let root = app.path().app_data_dir()?;
            let opened = Deps::system(Arc::new(TauriNotifier(app.handle().clone()))).map_err(|e| e.to_string()).and_then(|deps| Backend::open(&root, deps).map_err(|e| e.to_string()));
            let backend = match opened {
                Ok(b) => b,
                Err(e) => {
                    could_not_start(app.handle(), &root, &e);
                    return Ok(());
                }
            };
            backend.start_background();
            background::start(app, Arc::clone(&backend));
            app.manage(backend);
            app.manage(PendingLink(std::sync::Mutex::new(None)));
            // Started by a link (the browser's "Open in HorizonMods"): keep it for the page. Sign-in links are completed right away.
            let mut cold: Vec<String> = app.deep_link().get_current().ok().flatten().map(|u| u.iter().map(|x| x.to_string()).collect()).unwrap_or_default();
            cold.extend(std::env::args().filter(|a| a.starts_with("horizon://")));
            cold.dedup();
            for raw in cold {
                match deeplink::parse(&raw) {
                    Ok(deeplink::DeepLink::Auth { .. }) | Err(_) => handle_link(app.handle(), &raw),
                    Ok(link) => {
                        if let Some(p) = app.try_state::<PendingLink>() {
                            *p.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(link);
                        }
                    }
                }
            }
            let handle = app.handle().clone();
            app.deep_link().on_open_url(move |e| e.urls().iter().for_each(|u| handle_link(&handle, u.as_str())));
            // Installed builds register the scheme in the installer; development builds do it here.
            #[cfg(debug_assertions)]
            app.deep_link().register_all()?;
            // The SDK's test launchers (another identifier) stay out of the menu.
            #[cfg(target_os = "linux")]
            if let Some(file) = app.env().appimage.as_ref().filter(|_| app.config().identifier == "app.horizonmods.launcher")
                && let Err(e) = app.path().data_dir().map_err(|e| e.to_string()).and_then(|d| menu::add(&d, file.as_ref()).map_err(|e| e.to_string()))
            {
                eprintln!("HorizonMods could not be added to the application menu: {e}");
            }
            #[cfg(target_os = "linux")]
            if let Some(file) = app.env().appimage.as_ref().filter(|_| app.config().identifier == "app.horizonmods.launcher") {
                background::follow_appimage(app, file.as_ref());
            }
            // an AppImage has no installer
            #[cfg(all(target_os = "linux", not(debug_assertions)))]
            if app.env().appimage.is_some()
                && let Err(e) = app.deep_link().register_all()
            {
                eprintln!("horizon:// links could not be registered: {e}");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::hz_system_autostart_get,
            commands::hz_system_autostart_set,
            commands::hz_system_quit,
            commands::hz_game_status,
            commands::hz_game_rescan,
            commands::hz_game_add_folder,
            commands::hz_game_remove_install,
            commands::hz_game_hero,
            commands::hz_library_demo_seed,
            commands::hz_game_select_install,
            commands::hz_library_list,
            commands::hz_library_install_from_file,
            commands::hz_library_uninstall,
            commands::hz_library_repair,
            commands::hz_library_set_enabled,
            commands::hz_library_pin_version,
            commands::hz_library_set_tunable,
            commands::hz_catalog_discover,
            commands::hz_catalog_search,
            commands::hz_catalog_detail,
            commands::hz_catalog_install,
            commands::hz_loadouts_list,
            commands::hz_loadouts_create,
            commands::hz_loadouts_duplicate,
            commands::hz_loadouts_rename,
            commands::hz_loadouts_remove,
            commands::hz_loadouts_activate,
            commands::hz_loadouts_export,
            commands::hz_loadouts_import,
            commands::hz_loadouts_share,
            commands::hz_loadouts_unshare,
            commands::hz_loadouts_shared,
            commands::hz_loadouts_from,
            commands::hz_sequence_get,
            commands::hz_sequence_set,
            commands::hz_sequence_auto_sort,
            commands::hz_apply_preview,
            commands::hz_apply_launch,
            commands::hz_apply_reset_to_stock,
            commands::hz_apply_launch_state,
            commands::hz_transfers_list,
            commands::hz_transfers_pause,
            commands::hz_transfers_resume,
            commands::hz_transfers_cancel,
            commands::hz_system_pending_link,
            commands::hz_updates_check,
            commands::hz_updates_apply_mod,
            commands::hz_updates_apply_held,
            commands::hz_updates_held,
            commands::hz_index_status,
            commands::hz_index_refresh,
            commands::hz_updates_apply_app,
            commands::hz_updates_set_policy,
            commands::hz_settings_get,
            commands::hz_settings_update,
            commands::hz_account_get,
            commands::hz_account_sign_in,
            commands::hz_account_sign_out,
            commands::hz_account_sign_out_everywhere,
            commands::hz_account_delete,
            commands::hz_account_security,
            commands::hz_account_decisions,
            commands::hz_account_appeal,
            commands::hz_account_end_session,
            commands::hz_account_confirm_code,
            commands::hz_workshop_projects,
            commands::hz_workshop_create_project,
            commands::hz_workshop_scan_folder,
            commands::hz_workshop_import_repo,
            commands::hz_workshop_creator_status,
            commands::hz_account_age,
            commands::hz_account_set_birth,
            commands::hz_workshop_mark_adult,
            commands::hz_workshop_delete_project,
            commands::hz_workshop_keep_project,
            commands::hz_workshop_withdraw_version,
            commands::hz_workshop_delete_version,
            commands::hz_workshop_set_hidden,
            commands::hz_workshop_gallery,
            commands::hz_workshop_image,
            commands::hz_workshop_recent_commits,
            commands::hz_workshop_pack_pushed,
            commands::hz_workshop_pushed_commits,
            commands::hz_workshop_set_description,
            commands::hz_workshop_set_comments,
            commands::hz_workshop_set_changelog,
            commands::hz_workshop_set_works,
            commands::hz_workshop_publish_repo,
            commands::hz_workshop_capabilities,
            commands::hz_workshop_set_gallery,
            commands::hz_workshop_clear_gallery,
            commands::hz_catalog_gallery,
            commands::hz_catalog_rating,
            commands::hz_catalog_rate,
            commands::hz_catalog_notes,
            commands::hz_catalog_creator,
            commands::hz_catalog_following,
            commands::hz_catalog_follow,
            commands::hz_catalog_unfollow,
            commands::hz_catalog_bundles,
            commands::hz_catalog_bundle,
            commands::hz_account_bio,
            commands::hz_account_look,
            commands::hz_account_image,
            commands::hz_account_image_remove,
            commands::hz_account_set_look,
            commands::hz_catalog_notes_read,
            commands::hz_catalog_comments,
            commands::hz_catalog_comment_solved,
            commands::hz_workshop_creators,
            commands::hz_workshop_tokens,
            commands::hz_workshop_create_token,
            commands::hz_workshop_revoke_token,
            commands::hz_workshop_stats,
            commands::hz_workshop_team,
            commands::hz_workshop_comments_seen,
            commands::hz_workshop_team_set,
            commands::hz_team_list,
            commands::hz_team_answer,
            commands::hz_team_describe,
            commands::hz_catalog_comment_add,
            commands::hz_catalog_comment_mark,
            commands::hz_catalog_people,
            commands::hz_catalog_comment_like,
            commands::hz_catalog_recommend,
            commands::hz_catalog_notice_level,
            commands::hz_catalog_comment_edit,
            commands::hz_catalog_comment_delete,
            commands::hz_catalog_report,
            commands::hz_workshop_creator_apply,
            commands::hz_workshop_verify_forge,
            commands::hz_workshop_verify_radicle,
            commands::hz_workshop_remove_repo,
            commands::hz_system_open_url,
            commands::hz_system_defender_scan,
            commands::hz_system_notices,
            commands::hz_system_notices_read,
            commands::hz_workshop_build_pack,
            commands::hz_workshop_publish,
            commands::hz_system_pick_folder,
            commands::hz_system_pick_file,
            commands::hz_system_report,
            commands::hz_system_file_hash,
            commands::hz_ports_list,
            commands::hz_ports_installed,
            commands::hz_ports_activate,
            commands::hz_ports_uninstall,
            commands::hz_ports_use_folder,
            commands::hz_ports_detect,
            commands::hz_ports_use_existing,
            commands::hz_ports_followed,
            commands::hz_ports_follow,
            commands::hz_ports_unfollow,
            commands::hz_ports_mark_updated,
            commands::hz_ports_plan,
            commands::hz_ports_install,
            commands::hz_ports_check,
            commands::hz_ports_cancel,
            commands::hz_launcher_get,
            commands::hz_launcher_set,
            commands::hz_saves_get,
            commands::hz_saves_set,
            commands::hz_saves_snapshot,
            commands::hz_saves_find,
            commands::hz_saves_detect,
            commands::hz_saves_protect,
            commands::hz_saves_import,
            commands::hz_saves_export,
            commands::hz_saves_restore,
            commands::hz_saves_delete,
            commands::hz_system_is_online,
            commands::hz_system_loader_wanted,
        ])
        .run(tauri::generate_context!());
    if let Err(e) = result {
        no_window(&e.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::own_page;
    use tauri::Url;

    #[test]
    fn only_the_apps_own_pages_load_in_the_window() {
        let url = |s: &str| Url::parse(s).unwrap();
        for ok in ["tauri://localhost/", "tauri://localhost/garage", "http://tauri.localhost/", "https://tauri.localhost/index.html#x"] {
            assert!(own_page(&url(ok), None), "{ok}");
        }
        for bad in ["https://example.com/", "http://tauri.localhost:8080/", "https://tauri.localhost.example.com/", "tauri://evil/", "file:///C:/x.html", "data:text/html,x", "about:blank", "http://localhost:1420/"] {
            assert!(!own_page(&url(bad), None), "{bad}");
        }
        // the dev server only in a development build
        assert_eq!(own_page(&url("http://localhost:1420/garage"), Some(&url("http://localhost:1420"))), cfg!(debug_assertions));
        assert!(!own_page(&url("http://localhost:1421/"), Some(&url("http://localhost:1420"))));
    }
}
