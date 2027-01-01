# app-ui: screens, state, IPC

## Screens (routes use a hash router)
| Route | Screen | Notes |
|---|---|---|
| `/onboarding` | Onboarding | Shown until `settings.onboarded`. Welcome, game detection, deploy method, hooks (rendered from `game.hooks`, never hardcoded), Launch / Launch stock / Safe / Reset explainer. |
| `/` | Home | Game card, Launch + mode switch (Modded/Stock/Safe), preview dialog, Reset to stock, "Since your last visit" (updates for installed mods, replies, team messages, releases from followed creators; unread or newer than the last run, `hz.visit`) beside the Load horizon strip, library table, selected-mod panel. |
| `/discover` | Discover | When unfiltered, each mod appears once: a featured one from 6 mods, the server's sections as shelves from 12 (3 mods at least each), the rest in one grid. Search (150 ms debounce; a bundle code is only asked about for a link, a digit or all capitals), topic facets with counts, "Fits my build", "Contains code" (client side: plugin/hook), sort, mod window with badges (checked, contains a program, fits the game build, size) and a steady height across its tabs. NSFW hidden unless `settings.nsfw`. Offline: alert with retry. |
| `/garage` | Garage | Search, compat filter, sort, bulk on/off/uninstall, install from `.hzpack` via file picker, panel with version pin and options. Installed mods with an update say so; the list can be narrowed to them, and the mod's panel updates it (shown as Queued while on its way). |
| `/sequence` | Sequence | Drag and drop, Up/Down buttons, Alt+Arrow on a focused row, lock, Auto-sort, plain-language clash list with "Let X win". |
| `/loadouts` | Loadouts | Create, duplicate, delete (not the active one), activate, export, import, share by code (the mods that are on; the dialog names what is left out; the friend installs from the bundle page, with its install questions). Your shared codes are listed (with a retry if they can't be loaded); each can be copied or, after asking, stopped. |
| `/bundles` | Bundles | Public sets of mods, newest first, with a link from Discover. |
| `/transfers` | Transfers | Progress, speed, ETA, pause/resume/cancel. |
| `/updates` | Updates | Mod updates (a version for another game build can't be chosen; on a build the launcher does not know, a mod updates only when the person says so), per-mod policy, app update. One in Transfers says so instead of offering Update and is left out of "Update all"; one that is in leaves the list at once. |
| `/workshop` | Workshop | Guests see the sign-in gate. Projects, versions with live status, pack builder (live `checkPack` validation), publish. A line Folder, Details, Checks, Moderator, Published shows where the newest version is and what comes next (from the server's status and check result; before a first version, from the builder). The project list and the Comments tab carry counts of new comments and open bug reports. A published version's changelog can be changed; a moderator reads it first. A mod that was sent once has an Automation tab: publish tokens for a script or CI (made after a passkey check where the account has one, shown once and kept until dismissed, listed, revoked; a revoked one is no longer offered for copying). Statistics compare full days only and show today so far apart. |
| `/settings` | Settings | Sections (game, ports, saves, appearance, updates, privacy and content, notifications, help, shortcuts) with a list to jump between them; `?section=<id>` opens one. |
| `/sign-in` | Sign in | Account is optional; "Reset to stock" is always on this page. |

A mod page text typed in the Workshop and not sent stays while you look at another mod or screen, until the launcher closes.

Global: Ctrl+K palette, Ctrl+, settings, F5 refresh, Alt+Left/Right history. Toasts live in a polite live region; an offline banner shows when `system.isOnline()` / the `online` event says so. Layout holds down to 960x600 (shell min size, narrower nav and panels under 1240 px). `prefers-reduced-motion` disables all transitions.

## State
`src/state/store.ts` is one zustand store created per `Backend` (`createAppStore`), provided through `StoreContext`. It holds game, library, sequence (+clashes), loadouts, transfers, settings, account, launch state, Workshop projects, toasts, selection, palette flag. `refresh()` loads everything; `act(fn, okText)` turns a failed call into an error toast. A button that makes or sends something runs it through `useOnce` (`src/lib/once.ts`), so a double click does it once. The backend `on(...)` events keep transfers, game, launch, Workshop and online state live. Pure logic (reorder, auto-sort, clash explanations, load horizon) is in `src/lib/sequence.ts`.

A comment or bug report typed and not sent is kept per person and mod while the launcher runs, also when the mod page is closed. One that is too long (500 characters, 4,000 for a log) is not cut: the form says by how much, and for a log offers to keep only its end.

## IPC contract
`src/ipc/contract.ts` defines `Backend`. `MockBackend` (`ipc/mock.ts`) is used when `__TAURI_INTERNALS__` is absent (dev, tests). `ipc/tauri.ts` calls `invoke(<command>, { ...camelCaseArgs })`; Tauri maps keys to snake_case Rust params. Errors are rejected promises with a user-readable message (shown as a toast). Rules the shell must keep: `hz_apply_reset_to_stock` works without sign-in and with a damaged database; `hz_catalog_install` only queues a transfer; `hz_library_set_enabled` rejects while the game runs.

Events are emitted on `hz://<name>` with the payload type from `Events` in the contract: `hz://transfers` (full `Transfer[]`), `hz://game` (`GameStatus`), `hz://launch` (`LaunchState`), `hz://workshop` (`WorkshopProject[]`), `hz://online` (`boolean`).

### Commands
Arguments in braces; all return the contract type of the matching `Backend` method.

| Area | Command | Args |
|---|---|---|
| game | `hz_game_status` | |
| game | `hz_game_rescan` | |
| game | `hz_game_select_install` | `{ id }` |
| game | `hz_game_add_folder` | `{ path }` (the game's folder; the exe is found by its bytes, any file name; an .exe path also works; returns status with the new active install and its icon) |
| game | `hz_game_remove_install` | `{ id }` (a folder added by hand: takes its mods out, forgets it and its loadouts; returns status) |
| game | `hz_game_hero` | none; the game's banner (data URL) found by PNG header in the active install folder, or null |
| library | `hz_library_list` | |
| library | `hz_library_install_from_file` | `{ path }` |
| library | `hz_library_demo_seed` | none; installs placeholder mods that are missing, returns how many were added |
| library | `hz_library_uninstall` | `{ ident }` |
| library | `hz_library_repair` | `{ ident }` |
| library | `hz_library_set_enabled` | `{ ident, enabled }` |
| library | `hz_library_pin_version` | `{ ident, rev }` (rev null = unpin) |
| library | `hz_library_set_tunable` | `{ ident, key, value }` |
| catalog | `hz_catalog_discover` | |
| catalog | `hz_catalog_search` | `{ query }` (`SearchQuery`) |
| catalog | `hz_catalog_detail` | `{ ident }` |
| catalog | `hz_catalog_gallery` | `{ ident, limit? }` |
| catalog | `hz_catalog_rating` | `{ ident }` |
| catalog | `hz_catalog_rate` | `{ ident, stars }` |
| catalog | `hz_catalog_notes` | none |
| catalog | `hz_catalog_creator` | `{ handle }` |
| catalog | `hz_catalog_following` | none |
| catalog | `hz_catalog_follow` | `{ target }` (a creator's handle, or one mod as `owner/name`) |
| catalog | `hz_catalog_unfollow` | `{ target }` |
| catalog | `hz_catalog_bundle` | `{ code }` → `Bundle` (a shared set of mods by its 6-character code; `idents` holds only what this person can open) |
| account | `hz_account_bio` | `{ bio }` |
| account | `hz_account_look` | none |
| account | `hz_account_image` | `{ kind, data }` |
| account | `hz_account_image_remove` | `{ kind }` |
| account | `hz_account_set_look` | `{ avatar?, banner?, theme? }` |
| catalog | `hz_catalog_notes_read` | `{ ids }` (empty = all) |
| catalog | `hz_catalog_comments` | `{ ident, page }` → `{ items, next }` (newest first; `next` is the page with older ones, or null) |
| catalog | `hz_catalog_people` | `{ q }` → `[{ handle, avatar }]`: names that start with `q` (2 letters or more), for the list after "@"; signed in only |
| catalog | `hz_catalog_comment_add` | `{ ident, body, parent }` (`parent` is the comment replied to, or null) |
| catalog | `hz_catalog_comment_like` | `{ id, on }` → `{ likes, liked }` |
| catalog | `hz_catalog_recommend` | `{ ident, on }` → `{ count, mine, own }` (`on` null only reads) |
| catalog | `hz_catalog_notice_level` | `{ level }` → `{ level }`: `all`, `important` or `off` (null only reads) |
| catalog | `hz_catalog_comment_edit` | `{ id, body }` |
| catalog | `hz_catalog_comment_delete` | `{ id }` |
| catalog | `hz_catalog_report` | `{ kind, target, reason, detail }` |
| catalog | `hz_catalog_install` | `{ ident, rev }` |
| loadouts | `hz_loadouts_list` | |
| loadouts | `hz_loadouts_create` | `{ name }` |
| loadouts | `hz_loadouts_duplicate` | `{ id }` |
| loadouts | `hz_loadouts_rename` | `{ id, name }` |
| loadouts | `hz_loadouts_remove` | `{ id }` |
| loadouts | `hz_loadouts_activate` | `{ id }` |
| loadouts | `hz_loadouts_export` | `{ id, path }` → the name of the file written. A file that is there already is never replaced: the new one gets a number, `Name (2).hzloadout` |
| loadouts | `hz_loadouts_import` | `{ path }` |
| loadouts | `hz_loadouts_share` | `{ id }` → `{ code, link, shared, leftOut }` (the mods that are on, as an unlisted bundle of published mods; needs a sign-in) |
| loadouts | `hz_loadouts_unshare` | `{ code }` (the code stops opening) |
| loadouts | `hz_loadouts_shared` | → `[{ code, title, mods }]`: your own shared codes (`GET me/bundles`, unlisted ones) |
| loadouts | `hz_loadouts_from` | `{ name, idents }` → a new loadout with those mods on, not switched to; the ones not installed are its `missing` |
| sequence | `hz_sequence_get` | |
| sequence | `hz_sequence_set` | `{ order, locked }` |
| sequence | `hz_sequence_auto_sort` | |
| apply | `hz_apply_preview` | `{ mode }` |
| apply | `hz_apply_launch` | `{ mode }` (`modded`, `stock`, `safe`) |
| apply | `hz_apply_reset_to_stock` | |
| apply | `hz_apply_launch_state` | |
| transfers | `hz_transfers_list` | |
| transfers | `hz_transfers_pause` | `{ id }` |
| transfers | `hz_transfers_resume` | `{ id }` |
| transfers | `hz_transfers_cancel` | `{ id }` |
| updates | `hz_updates_check` | |
| updates | `hz_updates_apply_mod` | `{ ident }` (refused for an update `hz_updates_held` lists) |
| updates | `hz_updates_held` | → `HeldUpdate[]` (updates that wait for the person's word: the first one with code, or a pinned mod) |
| updates | `hz_updates_apply_held` | `{ ident }` (after they said yes; unpins the mod) |
| updates | `hz_index_status` | → `IndexStatus` (the signed index of reviewed releases: `off`, `missing`, `fresh`, `stale` or `expired`) |
| updates | `hz_index_refresh` | → `IndexStatus` (fetches the signed index; a bad or older one is refused; revoked installed mods are switched off) |
| updates | `hz_updates_apply_app` | |
| updates | `hz_updates_set_policy` | `{ ident, policy }` |
| settings | `hz_settings_get` | |
| settings | `hz_settings_update` | `{ patch }` |
| account | `hz_account_get` | |
| account | `hz_account_sign_in` | |
| account | `hz_account_sign_out` | |
| account | `hz_account_sign_out_everywhere` | (ends every session of the account on the server, then signs out here) |
| account | `hz_account_delete` | `{ handle }` → `Account` (deletes the account for good and signs out; `handle` is what the person typed to confirm) |
| account | `hz_account_security` | (the account's security level, passkeys, recovery codes left and sign-ins, as the server has them) |
| account | `hz_account_decisions` | → `TeamDecision[]` (what the team decided about the account and its mods, with what the person asked about each) |
| account | `hz_account_appeal` | `{ kind, reference, text }` (asks the team to look at one of them again, once) |
| account | `hz_account_end_session` | `{ id }` (ends one other sign-in of the account) |
| account | `hz_account_confirm_code` | (a one-time code the website's confirm page uses to check a passkey for this app's sign-in) |
| account | `hz_account_age` | |
| account | `hz_account_set_birth` | `{ year, month }` |
| workshop | `hz_workshop_projects` | |
| workshop | `hz_workshop_create_project` | `{ title, ident, adult }` |
| workshop | `hz_workshop_mark_adult` | `{ ident }` |
| workshop | `hz_workshop_delete_project` | `{ ident, reason }` → `true` while a moderator still has to decide (a mod that was published once; anything else is deleted at once). Deleted mods can be restored by the team for 30 days, then they are erased |
| workshop | `hz_workshop_keep_project` | `{ ident }` (takes back a request to delete a mod) |
| workshop | `hz_workshop_withdraw_version` | `{ ident, rev, reason }` (withdraws one of your versions, published or in review: it stops downloading at once; players see the reason) |
| workshop | `hz_workshop_delete_version` | `{ ident, rev }` (deletes one of your versions that is in review or was sent back for changes: the server removes it and its stored pack, and the version number is free again) |
| workshop | `hz_workshop_set_hidden` | `{ ident, hidden }` (hides your mod from the site or shows it again; installed copies are not affected) |
| workshop | `hz_workshop_gallery` | `{ ident }` |
| workshop | `hz_workshop_set_gallery` | `{ ident, paths, repo, pairs }` (repo optional: which verified repository the images are read from; pairs: `[before, after]` positions in paths) |
| workshop | `hz_workshop_clear_gallery` | `{ ident }` takes every screenshot of your mod down, published and waiting |
| workshop | `hz_workshop_scan_folder` | `{ folder }` |
| workshop | `hz_workshop_image` | `{ folder, rel }` |
| workshop | `hz_workshop_recent_commits` | `{ folder }` |
| workshop | `hz_workshop_pushed_commits` | `{ folder }` → `{ sha, subject, at }[]` (commits on the folder's upstream branch, newest first: what a pack can be published from) |
| workshop | `hz_workshop_set_description` | `{ ident, text }` |
| workshop | `hz_workshop_set_comments` | `{ ident, off }` |
| workshop | `hz_workshop_set_changelog` | `{ ident, rev, changelog }` → a new changelog of a published version; players keep the old one until a moderator approves it |
| workshop | `hz_workshop_comments_seen` | `{ ident }` → the creator or a co-author has the mod's comments on screen; they stop counting as new |
| catalog | `hz_catalog_comment_solved` | `{ id, solved, rev }` |
| workshop | `hz_workshop_tokens` | `{ ident }` |
| workshop | `hz_workshop_create_token` | `{ ident, name, days }` (the token is in this answer only) |
| workshop | `hz_workshop_revoke_token` | `{ ident, id }` |
| workshop | `hz_workshop_stats` | `{ ident }` → totals for a mod you own or co-author (`ModStats`): downloads per day for the last 180 UTC days, all-time downloads and release day per version, followers, ratings. Asked for only when the Statistics tab (or a shared mod's Statistics button) is opened. The dashboard compares a period with the one before only when the mod was out for all of it |
| workshop | `hz_workshop_team` | `{ ident }` |
| workshop | `hz_workshop_team_set` | `{ ident, handle, on }` |
| workshop | `hz_workshop_creators` | `{}` |
| workshop | `hz_team_list` | `{}` |
| workshop | `hz_team_answer` | `{ ident, accept }` |
| workshop | `hz_team_describe` | `{ ident, text }` |
| workshop | `hz_workshop_import_repo` | `{ url }` (GitHub, GitLab, Codeberg or Radicle; cloned with the creator's own git sign-in) |
| workshop | `hz_workshop_creator_status` | none (role and latest creator application) |
| workshop | `hz_workshop_creator_apply` | `{ about, link }` (apply for the creator role) |
| workshop | `hz_workshop_verify_forge` | `{ forge: "github"\|"gitlab"\|"codeberg", link }` (link optional; opens that forge's sign-in to prove you may publish from the repository: admin on GitHub and Codeberg, Maintainer or Owner on GitLab. Only an approved creator can choose the repository, otherwise it is the application link) |
| system | `hz_system_autostart_get` | none | `boolean`, started with the computer |
| system | `hz_system_quit` | none | ends the launcher, also when it only sits in the tray |
| system | `hz_system_autostart_set` | `{ on }` | starts the launcher hidden with the computer, or stops doing so |
| system | `hz_system_open_url` | `{ url }` (https or localhost only) |
| system | `hz_system_pending_link` | none (the horizon:// link the app was started with, once) |
| system | `hz_system_notices` | none (messages the launcher left and the UI has not shown yet, oldest first) |
| system | `hz_system_notices_read` | `{ ids }` (shown: not returned again) |
| workshop | `hz_workshop_remove_repo` | `{ repo }` (takes one repository off the verified list; published versions keep pointing at it) |
| workshop | `hz_workshop_verify_radicle` | `{ rid, passphrase }` (signs a challenge with your Radicle key on this computer; the passphrase is used once and never stored) |
| workshop | `hz_workshop_build_pack` | `{ folder, manifest, exclude }` (shell re-validates with its own checker; exclude: optional files and folders of the folder that stay out of the pack) |
| workshop | `hz_workshop_publish` | `{ req }` |
| workshop | `hz_workshop_publish_repo` | `{ req }` |
| workshop | `hz_workshop_capabilities` | none |
| system | `hz_system_pick_folder` | |
| system | `hz_system_pick_file` | `{ filters }` (extensions without dot; empty = any file) |
| workshop | `hz_workshop_pack_pushed` | `{ folder, commit, path, built }`: whether the pushed pack is the one just built (`null`: cannot tell) |
| system | `hz_system_report` | version, system and the end of the log as text |
| system | `hz_system_file_hash` | `{ path }` (SHA-256 and size of any file) |
| system | `hz_system_defender_scan` | `{ path }` (local Windows Defender scan of one file, nothing is uploaded or removed) |
| ports | `hz_ports_list` | |
| ports | `hz_ports_installed` | |
| ports | `hz_ports_activate` | `{ id }` (switch the port in use; saves carry over, needs the game closed) |
| ports | `hz_ports_uninstall` | `{ id, removeShaders, ownSaves }` (saves always stay; shaders only when asked; `ownSaves` puts back the saves set aside when it was added) |
| ports | `hz_ports_use_folder` | `{ name, folder }` (a core as a folder or .zip: any with a `horizon-core.json`, see `core_api.rs`, or larp and its forks, started through their `bin\launch.ps1`; `name` may be empty) |
| ports | `hz_ports_followed` | |
| ports | `hz_ports_follow` | `{ name, url }` |
| ports | `hz_ports_unfollow` | `{ url }` |
| ports | `hz_ports_mark_updated` | `{ url }` |
| ports | `hz_ports_plan` | `{ url }` |
| ports | `hz_ports_detect` | `{ url }` (looks for a copy of an installable port the person installed themselves; the program's path or nothing) |
| ports | `hz_ports_use_existing` | `{ name, url, path }` (uses that copy in place: its own settings, shaders and saves are left alone) |
| ports | `hz_ports_install` | `{ name, url, allowUnverified }` |
| ports | `hz_ports_cancel` | |
| ports | `hz_ports_check` | |
| launcher | `hz_launcher_get` | |
| launcher | `hz_launcher_set` | `{ exe, args, standalone }` |
| saves | `hz_saves_get` | |
| catalog | `hz_catalog_comment_mark` | `{ id, what, value }` |
| workshop | `hz_workshop_set_works` | `{ ident, rev, build, works }` |
| catalog | `hz_catalog_bundles` | `{ page }` |
| saves | `hz_saves_set` | `{ dir, keep }` |
| saves | `hz_saves_find` | (folders that look like saves and changed in the last half hour) |
| saves | `hz_saves_detect` | (the same with no time limit, for first run) |
| saves | `hz_saves_protect` | `{ dir }` (choose it and copy it at once) |
| saves | `hz_saves_import` | `{ path }` (a folder or .zip kept as a copy) |
| saves | `hz_saves_export` | `{ to }` |
| saves | `hz_saves_snapshot` | |
| saves | `hz_saves_restore` | `{ id }` |
| saves | `hz_saves_delete` | `{ id }` |
| system | `hz_system_is_online` | |
| system | `hz_system_loader_wanted` | |
