//! The IPC commands. Each is a thin wrapper: run the core call off the UI thread, map the error to text.
use crate::core::dto::{
    Account, ApplyPreview, BuiltPack, ConfirmCode, FileHash, FolderScan, LocalNotice, ScanResult, SharedCode, SharedLoadout, GameStatus, LaunchMode, LaunchState, LibraryMod, Loadout, PublishRequest, SequenceState, Settings,
    SettingsPatch, Transfer, UpdatePolicy, UpdateReport, WorkshopProject,
};
use crate::core::Backend;
use crate::error::{invalid, user_message};
use hz_kernel::AppError;
use serde_json::Value;
use std::sync::{Arc, Mutex, TryLockError};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder};
use tauri_plugin_updater::UpdaterExt;

type Shared<'a> = State<'a, Arc<Backend>>;
type CmdResult<T> = Result<T, String>;

/// Core calls block (disk, network, SQLite), so they never run on the UI thread.
async fn run<T: Send + 'static>(state: Shared<'_>, f: impl FnOnce(&Arc<Backend>) -> Result<T, AppError> + Send + 'static) -> CmdResult<T> {
    let backend = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || f(&backend))
        .await
        .map_err(|e| format!("The operation stopped unexpectedly: {e}"))?
        .map_err(|e| user_message(&e))
}

macro_rules! commands {
    ($($(#[$m:meta])* $name:ident($($arg:ident: $ty:ty),*) -> $ret:ty = |$b:ident| $body:expr;)*) => {
        $(
            #[tauri::command]
            pub async fn $name(state: Shared<'_>, $($arg: $ty),*) -> CmdResult<$ret> {
                run(state, move |$b| $body).await
            }
        )*
    };
}

commands! {
    hz_game_status() -> GameStatus = |b| Ok(b.game_status_found());
    hz_game_rescan() -> GameStatus = |b| b.rescan();
    hz_game_add_folder(path: String) -> GameStatus = |b| b.add_game_folder(&path);
    hz_game_remove_install(id: String) -> GameStatus = |b| b.remove_install(&id);
    hz_game_hero() -> Option<String> = |b| Ok(b.game_hero());
    hz_library_demo_seed() -> u32 = |b| b.demo_seed();
    hz_game_select_install(id: String) -> GameStatus = |b| b.select_install(&id);

    hz_library_list() -> Vec<LibraryMod> = |b| b.library_list();
    hz_library_install_from_file(path: String) -> LibraryMod = |b| b.library_install_from_file(&path);
    hz_library_uninstall(ident: String) -> () = |b| b.library_uninstall(&ident);
    hz_library_repair(ident: String) -> Transfer = |b| b.library_repair(&ident);
    hz_library_set_enabled(ident: String, enabled: bool) -> () = |b| b.library_set_enabled(&ident, enabled);
    hz_library_pin_version(ident: String, rev: Option<String>) -> () = |b| b.library_pin_version(&ident, rev.as_deref());
    hz_library_set_tunable(ident: String, key: String, value: Value) -> () = |b| b.library_set_tunable(&ident, &key, value);

    hz_catalog_discover() -> Value = |b| b.catalog_discover();
    hz_catalog_search(query: Value) -> Value = |b| b.catalog_search(query);
    hz_catalog_detail(ident: String) -> Value = |b| b.catalog_detail(&ident);
    hz_catalog_gallery(ident: String, limit: Option<usize>) -> Vec<String> = |b| b.catalog_gallery(&ident, limit);
    hz_catalog_rating(ident: String) -> Value = |b| b.catalog_rating(&ident);
    hz_catalog_rate(ident: String, stars: u8) -> Value = |b| b.catalog_rate(&ident, stars);
    hz_catalog_notes() -> Value = |b| b.catalog_notes();
    hz_catalog_creator(handle: String) -> Value = |b| b.catalog_creator(&handle);
    hz_catalog_following() -> Value = |b| b.catalog_following();
    hz_catalog_follow(target: String) -> () = |b| b.catalog_follow(&target);
    hz_catalog_unfollow(target: String) -> () = |b| b.catalog_unfollow(&target);
    hz_catalog_bundles(page: u32) -> Value = |b| b.catalog_bundles(page);
    hz_catalog_bundle(code: String) -> Value = |b| b.catalog_bundle(&code);
    hz_account_bio(bio: String) -> String = |b| b.account_bio(&bio);
    hz_account_look() -> Value = |b| b.account_look();
    hz_account_image(kind: String, data: String) -> Value = |b| b.account_image(&kind, &data);
    hz_account_image_remove(kind: String) -> Value = |b| b.account_image_remove(&kind);
    hz_account_set_look(avatar: Option<String>, banner: Option<String>, theme: Option<String>) -> Value = |b| b.account_set_look(avatar.as_deref(), banner.as_deref(), theme.as_deref());
    hz_catalog_notes_read(ids: Vec<String>) -> () = |b| b.catalog_notes_read(&ids);
    hz_catalog_comments(ident: String, page: Option<u32>, bugs: Option<bool>) -> Value = |b| b.catalog_comments(&ident, page.unwrap_or(1), bugs.unwrap_or(false));
    hz_catalog_people(q: String) -> Value = |b| b.catalog_people(&q);
    hz_catalog_comment_add(ident: String, body: String, parent: Option<String>, bug: Option<bool>, details: Option<String>) -> Value = |b| b.catalog_comment_add(&ident, &body, parent.as_deref(), bug.unwrap_or(false), details.as_deref());
    hz_catalog_comment_mark(id: String, what: String, value: serde_json::Value) -> () = |b| b.catalog_comment_mark(&id, &what, &value);
    hz_catalog_comment_solved(id: String, solved: bool, rev: Option<String>) -> () = |b| b.catalog_comment_solved(&id, solved, rev.as_deref());
    hz_workshop_creators() -> Value = |b| b.workshop_creators();
    hz_workshop_tokens(ident: String) -> Value = |b| b.workshop_tokens(&ident);
    hz_workshop_create_token(ident: String, name: String, days: u32) -> Value = |b| b.workshop_create_token(&ident, &name, days);
    hz_workshop_revoke_token(ident: String, id: String) -> () = |b| b.workshop_revoke_token(&ident, &id);
    hz_workshop_team(ident: String) -> Value = |b| b.workshop_team(&ident);
    hz_workshop_team_set(ident: String, handle: String, on: bool) -> () = |b| b.workshop_team_set(&ident, &handle, on);
    hz_workshop_comments_seen(ident: String) -> () = |b| b.workshop_comments_seen(&ident);
    hz_workshop_stats(ident: String) -> Value = |b| b.workshop_stats(&ident);
    hz_team_list() -> Value = |b| b.team_list();
    hz_team_answer(ident: String, accept: bool) -> () = |b| b.team_answer(&ident, accept);
    hz_team_describe(ident: String, text: String) -> () = |b| b.team_describe(&ident, &text);
    hz_catalog_comment_like(id: String, on: bool) -> Value = |b| b.catalog_comment_like(&id, on);
    hz_catalog_recommend(ident: String, on: Option<bool>) -> Value = |b| b.catalog_recommend(&ident, on);
    hz_catalog_notice_level(level: Option<String>) -> Value = |b| b.catalog_notice_level(level.as_deref());
    hz_catalog_comment_edit(id: String, body: String) -> Value = |b| b.catalog_comment_edit(&id, &body);
    hz_catalog_comment_delete(id: String) -> () = |b| b.catalog_comment_delete(&id);
    hz_catalog_report(kind: String, target: String, reason: String, detail: String) -> () = |b| b.catalog_report(&kind, &target, &reason, &detail);
    hz_catalog_install(ident: String, rev: Option<String>) -> Transfer = |b| b.catalog_install(&ident, rev.as_deref());

    hz_loadouts_list() -> Vec<Loadout> = |b| b.loadouts_list();
    hz_loadouts_create(name: String) -> Loadout = |b| b.loadouts_create(&name);
    hz_loadouts_rename(id: String, name: String) -> Loadout = |b| b.loadouts_rename(&id, &name);
    hz_loadouts_duplicate(id: String) -> Loadout = |b| b.loadouts_duplicate(&id);
    hz_loadouts_remove(id: String) -> () = |b| b.loadouts_remove(&id);
    hz_loadouts_activate(id: String) -> () = |b| b.loadouts_activate(&id);
    hz_loadouts_export(id: String, path: String) -> () = |b| b.loadouts_export(&id, &path);
    hz_loadouts_import(path: String) -> Loadout = |b| b.loadouts_import(&path);
    hz_loadouts_share(id: String) -> SharedLoadout = |b| b.loadouts_share(&id);
    hz_loadouts_unshare(code: String) -> () = |b| b.loadouts_unshare(&code);
    hz_loadouts_shared() -> Vec<SharedCode> = |b| b.loadouts_shared();
    hz_loadouts_from(name: String, idents: Vec<String>) -> Loadout = |b| b.loadouts_from(&name, &idents);

    hz_sequence_get() -> SequenceState = |b| b.sequence_get();
    hz_sequence_set(order: Vec<String>, locked: Vec<String>) -> SequenceState = |b| b.sequence_set(&order, &locked);
    hz_sequence_auto_sort() -> SequenceState = |b| b.sequence_auto_sort();

    hz_apply_preview(mode: LaunchMode) -> ApplyPreview = |b| b.apply_preview(mode);
    hz_apply_launch(mode: LaunchMode) -> () = |b| b.launch(mode);
    hz_apply_reset_to_stock() -> Vec<String> = |b| b.reset_to_stock();
    hz_apply_launch_state() -> LaunchState = |b| Ok(b.launch_state());

    hz_transfers_list() -> Vec<Transfer> = |b| Ok(b.transfers_list());
    hz_transfers_pause(id: String) -> () = |b| b.transfer_pause(&id);
    hz_transfers_resume(id: String) -> () = |b| b.transfer_resume(&id);
    hz_transfers_cancel(id: String) -> () = |b| b.transfer_cancel(&id);

    hz_updates_apply_mod(ident: String) -> Transfer = |b| b.updates_apply_mod(&ident);
    hz_updates_apply_held(ident: String) -> Transfer = |b| b.updates_apply_held(&ident);
    hz_updates_held() -> Vec<crate::core::dto::HeldUpdate> = |b| b.updates_held();
    hz_index_status() -> crate::core::dto::IndexStatus = |b| Ok(b.index_status());
    hz_index_refresh() -> crate::core::dto::IndexStatus = |b| b.index_refresh();
    hz_updates_set_policy(ident: String, policy: UpdatePolicy) -> () = |b| b.updates_set_policy(&ident, policy);

    hz_settings_get() -> Settings = |b| Ok(b.settings_get());
    hz_settings_update(patch: SettingsPatch) -> Settings = |b| b.settings_update(patch);

    hz_account_get() -> Account = |b| Ok(b.account_get());
    hz_account_sign_in() -> Account = |b| b.account_sign_in();
    hz_account_sign_out() -> Account = |b| b.account_sign_out();
    hz_account_sign_out_everywhere() -> Account = |b| b.account_sign_out_everywhere();
    hz_account_delete(handle: String) -> Account = |b| b.account_delete(&handle);
    hz_account_security() -> Value = |b| b.account_security();
    hz_account_decisions() -> Value = |b| b.account_decisions();
    hz_account_appeal(kind: String, reference: String, text: String) -> () = |b| b.account_appeal(&kind, &reference, &text);
    hz_account_end_session(id: String) -> () = |b| b.account_end_session(&id);
    hz_account_confirm_code() -> ConfirmCode = |b| b.account_confirm_code();
    hz_account_age() -> Value = |b| b.account_age();
    hz_account_set_birth(year: i32, month: u32) -> Value = |b| b.account_set_birth(year, month);

    hz_workshop_projects() -> Vec<WorkshopProject> = |b| b.workshop_projects();
    hz_workshop_create_project(title: String, ident: String, adult: bool) -> WorkshopProject = |b| b.workshop_create_project(&title, &ident, adult);
    hz_workshop_mark_adult(ident: String) -> () = |b| b.workshop_mark_adult(&ident);
    hz_workshop_delete_project(ident: String, reason: String) -> bool = |b| b.workshop_delete_project(&ident, &reason);
    hz_workshop_keep_project(ident: String) -> () = |b| b.workshop_keep_project(&ident);
    hz_workshop_withdraw_version(ident: String, rev: String, reason: String) -> () = |b| b.workshop_withdraw_version(&ident, &rev, &reason);
    hz_workshop_delete_version(ident: String, rev: String) -> () = |b| b.workshop_delete_version(&ident, &rev);
    hz_workshop_set_hidden(ident: String, hidden: bool) -> () = |b| b.workshop_set_hidden(&ident, hidden);
    hz_workshop_gallery(ident: String) -> Value = |b| b.workshop_gallery(&ident);
    hz_workshop_set_gallery(ident: String, paths: Vec<String>, repo: Option<String>, pairs: Option<Vec<(u8, u8)>>) -> Value = |b| b.workshop_set_gallery(&ident, &paths, repo.as_deref(), &pairs.unwrap_or_default());
    hz_workshop_clear_gallery(ident: String) -> () = |b| b.workshop_clear_gallery(&ident);
    hz_workshop_scan_folder(folder: String) -> FolderScan = |b| b.workshop_scan_folder(&folder);
    hz_workshop_recent_commits(folder: String) -> Vec<String> = |b| b.workshop_recent_commits(&folder);
    hz_workshop_pack_pushed(folder: String, commit: Option<String>, path: String, built: String) -> Option<bool> = |b| b.workshop_pack_pushed(&folder, commit.as_deref(), &path, &built);
    hz_workshop_pushed_commits(folder: String) -> Vec<crate::core::dto::PushedCommit> = |b| b.workshop_pushed_commits(&folder);
    hz_workshop_image(folder: String, rel: String) -> Value = |b| b.workshop_image(&folder, &rel);
    hz_workshop_set_description(ident: String, text: String) -> () = |b| b.workshop_set_description(&ident, &text);
    hz_workshop_set_works(ident: String, rev: String, build: String, works: bool) -> () = |b| b.workshop_set_works(&ident, &rev, &build, works);
    hz_workshop_set_changelog(ident: String, rev: String, changelog: String) -> () = |b| b.workshop_set_changelog(&ident, &rev, &changelog);
    hz_workshop_set_comments(ident: String, off: bool) -> () = |b| b.workshop_set_comments(&ident, off);
    hz_workshop_import_repo(url: String) -> FolderScan = |b| b.workshop_import_repo(&url);
    hz_workshop_creator_status() -> Value = |b| b.workshop_creator_status();
    hz_workshop_creator_apply(about: String, link: String) -> Value = |b| b.workshop_creator_apply(&about, &link);
    hz_workshop_verify_forge(forge: String, link: Option<String>) -> Value = |b| b.workshop_verify_forge(&forge, link.as_deref());
    hz_workshop_verify_radicle(rid: String, passphrase: String) -> Value = |b| b.workshop_verify_radicle(&rid, &passphrase);
    hz_workshop_remove_repo(repo: String) -> Value = |b| b.workshop_remove_repo(&repo);
    hz_workshop_build_pack(folder: String, manifest: Value, exclude: Option<Vec<String>>) -> BuiltPack = |b| b.workshop_build_pack(&folder, &manifest, &exclude.unwrap_or_default());
    hz_workshop_publish(req: PublishRequest) -> WorkshopProject = |b| b.workshop_publish(&req);
    hz_workshop_publish_repo(req: PublishRequest) -> WorkshopProject = |b| b.workshop_publish_repo(&req);
    hz_workshop_capabilities() -> Value = |b| b.workshop_capabilities();

    hz_ports_use_folder(name: String, folder: String) -> crate::core::port_install::PortInstalled = |b| b.ports_use_folder(&name, &folder);
    hz_ports_detect(url: String) -> Option<String> = |b| Ok(b.ports_detect(&url));
    hz_ports_use_existing(name: String, url: String, path: String) -> crate::core::port_install::PortInstalled = |b| b.ports_use_existing(&name, &url, &path);
    hz_ports_installed() -> Vec<crate::core::port_store::InstalledView> = |b| Ok(b.ports_installed());
    hz_ports_activate(id: String) -> crate::core::launcher::Launcher = |b| b.ports_activate(&id);
    hz_ports_uninstall(id: String, remove_shaders: bool, own_saves: Option<bool>) -> Vec<crate::core::port_store::InstalledView> = |b| b.ports_uninstall_with(&id, remove_shaders, own_saves.unwrap_or(false));
    hz_ports_list() -> crate::core::ports::Ports = |b| b.ports_list();
    hz_ports_followed() -> Vec<crate::core::ports::Followed> = |b| Ok(b.ports_followed());
    hz_ports_follow(name: String, url: String) -> Vec<crate::core::ports::Followed> = |b| b.ports_follow(&name, &url);
    hz_ports_unfollow(url: String) -> Vec<crate::core::ports::Followed> = |b| b.ports_unfollow(&url);
    hz_ports_mark_updated(url: String) -> Vec<crate::core::ports::Followed> = |b| b.ports_mark_updated(&url);
    hz_ports_plan(url: String) -> crate::core::port_install::PortPlan = |b| b.ports_plan(&url);
    hz_ports_install(name: String, url: String, allow_unverified: bool) -> crate::core::port_install::PortInstalled = |b| b.ports_install(&name, &url, allow_unverified);
    hz_ports_cancel() -> () = |b| { b.ports_cancel(); Ok(()) };
    hz_ports_check() -> Vec<crate::core::ports::PortUpdate> = |b| Ok(b.ports_check());
    hz_launcher_get() -> crate::core::launcher::Launcher = |b| Ok(b.launcher_get());
    hz_launcher_set(exe: String, args: String, standalone: bool) -> crate::core::launcher::Launcher = |b| b.launcher_set(&exe, &args, standalone);
    hz_saves_get() -> crate::core::snapshots::Saves = |b| b.saves_get();
    hz_saves_set(dir: String, keep: u32) -> crate::core::snapshots::Saves = |b| b.saves_set(&dir, keep);
    hz_saves_find() -> Vec<crate::core::saves_find::Found> = |b| Ok(b.saves_find());
    hz_saves_detect() -> Vec<crate::core::saves_find::Found> = |b| Ok(b.saves_detect());
    hz_saves_protect(dir: String) -> crate::core::snapshots::Saves = |b| b.saves_protect(&dir);
    hz_saves_import(path: String) -> crate::core::snapshots::Saves = |b| b.saves_import(&path);
    hz_saves_export(to: String) -> String = |b| b.saves_export(&to);
    hz_saves_snapshot() -> crate::core::snapshots::Saves = |b| b.snapshot_now();
    hz_saves_restore(id: String) -> crate::core::snapshots::Saves = |b| b.snapshot_restore(&id);
    hz_saves_delete(id: String) -> crate::core::snapshots::Saves = |b| b.snapshot_delete(&id);
    hz_system_is_online() -> bool = |b| Ok(b.is_online());
    hz_system_loader_wanted() -> bool = |b| Ok(b.system_loader_wanted());
    hz_system_open_url(url: String) -> () = |b| b.open_url(&url);
    hz_system_defender_scan(path: String) -> ScanResult = |b| b.defender_scan(&path);
    hz_system_notices() -> Vec<LocalNotice> = |b| b.notices_unread();
    hz_system_notices_read(ids: Vec<i64>) -> () = |b| b.notices_read(&ids);
    hz_system_report() -> String = |b| Ok(b.report_text());
    hz_system_file_hash(path: String) -> FileHash = |b| b.file_hash(&path);
}

fn extension_ok(e: &str) -> bool {
    (1..=10).contains(&e.len()) && e.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Asks the update server whether a newer, correctly signed build exists. No release yet means "no update".
async fn newer_app_version(app: &AppHandle) -> Result<Option<String>, ()> {
    if cfg!(debug_assertions) {
        return Ok(None); // development builds are never replaced
    }
    match app.updater().map_err(|_| ())?.check().await {
        Ok(found) => Ok(found.map(|u| u.version)),
        Err(tauri_plugin_updater::Error::ReleaseNotFound) => Ok(None),
        Err(_) => Err(()),
    }
}

/// The link the app was started with, once (see `PendingLink`).
#[tauri::command]
pub fn hz_system_pending_link(pending: State<'_, crate::PendingLink>) -> Option<crate::core::deeplink::DeepLink> {
    pending.0.lock().unwrap_or_else(|e| e.into_inner()).take()
}

#[tauri::command]
pub async fn hz_updates_check(app: AppHandle, state: Shared<'_>) -> CmdResult<UpdateReport> {
    let mut report = run(state, |b| b.updates_check()).await?;
    match newer_app_version(&app).await {
        Ok(v) => report.app.available = v,
        Err(()) => report.app.failed = true,
    }
    Ok(report)
}

/// Downloads the signed installer, verifies its signature (done by the updater), installs it and restarts.
#[tauri::command]
pub async fn hz_updates_apply_app(app: AppHandle, state: Shared<'_>) -> CmdResult<()> {
    let backend = state.inner().clone();
    run(state, |b| b.ready_to_restart()).await?;
    let update = app.updater().map_err(|e| e.to_string())?.check().await.map_err(|_| "Could not reach the update server.".to_owned())?.ok_or_else(|| "HorizonMods is already up to date.".to_owned())?;
    let teller = backend.clone();
    let (mut done, mut told) = (0u64, None::<std::time::Instant>);
    let progress = move |chunk: usize, total: Option<u64>| {
        done += chunk as u64;
        if told.is_none_or(|t| t.elapsed().as_millis() >= 200) {
            told = Some(std::time::Instant::now());
            teller.emit("appUpdate", &serde_json::json!({ "done": done, "total": total.unwrap_or(0) }));
        }
    };
    let bytes = update.download(progress, || {}).await.map_err(|_| "The update could not be downloaded. Nothing was changed.".to_owned())?;
    // the game may have been started while it downloaded
    tauri::async_runtime::spawn_blocking(move || backend.ready_to_restart()).await.map_err(|e| e.to_string())?.map_err(|e| user_message(&e))?;
    // the person is looking at the app: what comes back after the update must be visible
    if let Ok(dir) = tauri::Manager::path(&app).app_data_dir() {
        let _ = std::fs::write(dir.join(crate::background::SHOW_ONCE), "");
    }
    update.install(bytes).map_err(|_| "The update could not be installed. Nothing was changed.".to_owned())?;
    app.restart();
}

/// The window to choose a file or folder in belongs to the launcher's: it stands over it, and the launcher waits for it.
fn file_window(app: &AppHandle) -> FileDialogBuilder<tauri::Wry> {
    let dialog = app.dialog().file();
    match app.get_webview_window("main") {
        Some(main) => dialog.set_parent(&main),
        None => dialog,
    }
}

static CHOOSING: Mutex<()> = Mutex::new(());

/// One of these windows at a time. It takes a moment to open, and a second click until then counts as nothing chosen.
fn choose_once<T>(choosing: &Mutex<()>, choose: impl FnOnce() -> Option<T>) -> Option<T> {
    let _this_one = match choosing.try_lock() {
        Ok(free) => free,
        Err(TryLockError::Poisoned(free)) => free.into_inner(),
        Err(TryLockError::WouldBlock) => return None,
    };
    choose()
}

#[tauri::command]
pub async fn hz_system_pick_folder(app: AppHandle) -> CmdResult<Option<String>> {
    let picked = tauri::async_runtime::spawn_blocking(move || choose_once(&CHOOSING, || file_window(&app).blocking_pick_folder())).await.map_err(|e| e.to_string())?;
    Ok(picked.and_then(|p| p.into_path().ok()).map(|p| p.display().to_string()))
}

#[tauri::command]
pub async fn hz_system_pick_file(app: AppHandle, filters: Vec<String>) -> CmdResult<Option<String>> {
    if !filters.iter().all(|f| extension_ok(f)) {
        return Err(user_message(&invalid("That file type filter is not valid.")));
    }
    let picked = tauri::async_runtime::spawn_blocking(move || {
        // GTK tells MOD.ZIP and mod.zip apart
        let upper: Vec<String> = filters.iter().map(|f| f.to_uppercase()).filter(|_| cfg!(target_os = "linux")).collect();
        let exts: Vec<&str> = filters.iter().chain(&upper).map(String::as_str).collect();
        // no filter means any file
        choose_once(&CHOOSING, || {
            let dialog = file_window(&app);
            if exts.is_empty() { dialog } else { dialog.add_filter("Files", &exts) }.blocking_pick_file()
        })
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(picked.and_then(|p| p.into_path().ok()).map(|p| p.display().to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_click_opens_no_second_file_window() {
        let choosing = Mutex::new(());
        let first = choose_once(&choosing, || {
            assert_eq!(choose_once(&choosing, || Some("second")), None, "the first one is still open");
            Some("first")
        });
        assert_eq!(first, Some("first"));
        assert_eq!(choose_once(&choosing, || Some("later")), Some("later"), "closed, so the next one opens");
    }

    #[test]
    fn filter_extensions_are_plain() {
        assert!(extension_ok("hzpack"));
        assert!(!extension_ok("*"));
        assert!(!extension_ok("a/b"));
        assert!(!extension_ok(""));
    }
}

/// Whether the system starts the launcher (without its window) when the person signs in to the computer.
#[tauri::command]
pub fn hz_system_autostart_get(app: tauri::AppHandle) -> bool {
    use tauri_plugin_autostart::ManagerExt;
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
pub fn hz_system_autostart_set(app: tauri::AppHandle, on: bool) -> Result<(), String> {
    use tauri_plugin_autostart::ManagerExt;
    let auto = app.autolaunch();
    let done = if on { auto.enable() } else { auto.disable() };
    done.map_err(|e| format!("The system did not accept the change: {e}"))
}

#[tauri::command]
pub fn hz_system_quit(app: tauri::AppHandle) {
    app.exit(0);
}
