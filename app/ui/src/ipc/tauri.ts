// Maps every Backend method to a Tauri command named hz_<area>_<verb>. Arguments are sent as one
// camelCase object (Tauri maps them to snake_case Rust parameters). Events arrive on `hz://<event>`.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Backend, Events, Unsubscribe } from "./contract";

const call = <T>(cmd: string, args?: Record<string, unknown>) => invoke<T>(cmd, args);

export const tauriBackend: Backend = {
  game: {
    status: () => call("hz_game_status"),
    rescan: () => call("hz_game_rescan"),
    selectInstall: (id) => call("hz_game_select_install", { id }),
    addFolder: (path) => call("hz_game_add_folder", { path }),
    hero: () => call("hz_game_hero"),
  },
  library: {
    list: () => call("hz_library_list"),
    installFromFile: (path) => call("hz_library_install_from_file", { path }),
    demoSeed: () => call("hz_library_demo_seed"),
    uninstall: (ident) => call("hz_library_uninstall", { ident }),
    repair: (ident) => call("hz_library_repair", { ident }),
    setEnabled: (ident, enabled) => call("hz_library_set_enabled", { ident, enabled }),
    pinVersion: (ident, rev) => call("hz_library_pin_version", { ident, rev }),
    setTunable: (ident, key, value) => call("hz_library_set_tunable", { ident, key, value }),
  },
  catalog: {
    discover: () => call("hz_catalog_discover"),
    search: (query) => call("hz_catalog_search", { query }),
    detail: (ident) => call("hz_catalog_detail", { ident }),
    gallery: (ident, limit) => call("hz_catalog_gallery", { ident, limit: limit ?? null }),
    rating: (ident) => call("hz_catalog_rating", { ident }),
    rate: (ident, stars) => call("hz_catalog_rate", { ident, stars }),
    comments: (ident) => call("hz_catalog_comments", { ident }),
    addComment: (ident, body) => call("hz_catalog_comment_add", { ident, body }),
    editComment: (id, body) => call("hz_catalog_comment_edit", { id, body }),
    deleteComment: async (id) => { await call("hz_catalog_comment_delete", { id }); },
    report: async (kind, target, reason, detail) => { await call("hz_catalog_report", { kind, target, reason, detail }); },
    install: (ident, rev) => call("hz_catalog_install", { ident, rev: rev ?? null }),
  },
  loadouts: {
    list: () => call("hz_loadouts_list"),
    create: (name) => call("hz_loadouts_create", { name }),
    duplicate: (id) => call("hz_loadouts_duplicate", { id }),
    remove: (id) => call("hz_loadouts_remove", { id }),
    activate: (id) => call("hz_loadouts_activate", { id }),
    exportTo: (id, path) => call("hz_loadouts_export", { id, path }),
    importFrom: (path) => call("hz_loadouts_import", { path }),
  },
  sequence: {
    get: () => call("hz_sequence_get"),
    set: (order, locked) => call("hz_sequence_set", { order, locked }),
    autoSort: () => call("hz_sequence_auto_sort"),
  },
  apply: {
    preview: (mode) => call("hz_apply_preview", { mode }),
    launch: (mode) => call("hz_apply_launch", { mode }),
    resetToStock: () => call("hz_apply_reset_to_stock"),
    launchState: () => call("hz_apply_launch_state"),
  },
  transfers: {
    list: () => call("hz_transfers_list"),
    pause: (id) => call("hz_transfers_pause", { id }),
    resume: (id) => call("hz_transfers_resume", { id }),
    cancel: (id) => call("hz_transfers_cancel", { id }),
  },
  updates: {
    check: () => call("hz_updates_check"),
    applyMod: (ident) => call("hz_updates_apply_mod", { ident }),
    applyApp: () => call("hz_updates_apply_app"),
    setPolicy: (ident, policy) => call("hz_updates_set_policy", { ident, policy }),
  },
  settings: {
    get: () => call("hz_settings_get"),
    update: (patch) => call("hz_settings_update", { patch }),
  },
  account: {
    get: () => call("hz_account_get"),
    signIn: () => call("hz_account_sign_in"),
    signOut: () => call("hz_account_sign_out"),
    age: () => call("hz_account_age"),
    setBirth: (year, month) => call("hz_account_set_birth", { year, month }),
  },
  workshop: {
    projects: () => call("hz_workshop_projects"),
    createProject: (title, ident, adult = false) => call("hz_workshop_create_project", { title, ident, adult }),
    markAdult: (ident) => call("hz_workshop_mark_adult", { ident }),
    gallery: (ident) => call("hz_workshop_gallery", { ident }),
    setGallery: async (ident, paths) => { await call("hz_workshop_set_gallery", { ident, paths }); },
    scanFolder: (folder) => call("hz_workshop_scan_folder", { folder }),
    recentCommits: (folder) => call("hz_workshop_recent_commits", { folder }),
    image: (folder, path) => call("hz_workshop_image", { folder, rel: path }),
    setDescription: async (ident, text) => { await call("hz_workshop_set_description", { ident, text }); },
    importRepo: (url) => call("hz_workshop_import_repo", { url }),
    creatorStatus: () => call("hz_workshop_creator_status"),
    applyCreator: (about, link) => call("hz_workshop_creator_apply", { about, link }),
    verifyGithub: (link) => call("hz_workshop_verify_github", { link }),
    verifyRadicle: (rid, passphrase) => call("hz_workshop_verify_radicle", { rid, passphrase }),
    buildPack: (folder, manifest) => call("hz_workshop_build_pack", { folder, manifest }),
    publish: (req) => call("hz_workshop_publish", { req }),
    capabilities: () => call("hz_workshop_capabilities"),
    publishFromRepo: (req) => call("hz_workshop_publish_repo", { req }),
  },
  ports: {
    list: () => call("hz_ports_list"),
    followed: () => call("hz_ports_followed"),
    follow: (name, url) => call("hz_ports_follow", { name, url }),
    unfollow: (url) => call("hz_ports_unfollow", { url }),
    markUpdated: (url) => call("hz_ports_mark_updated", { url }),
    plan: (url) => call("hz_ports_plan", { url }),
    install: (name, url, allowUnverified) => call("hz_ports_install", { name, url, allowUnverified }),
    check: () => call("hz_ports_check"),
  },
  launcher: {
    get: () => call("hz_launcher_get"),
    set: (exe, args, standalone) => call("hz_launcher_set", { exe, args, standalone }),
  },
  system: {
    pickFolder: () => call("hz_system_pick_folder"),
    pickFile: (filters) => call("hz_system_pick_file", { filters }),
    isOnline: () => call("hz_system_is_online"),
    loaderWanted: () => call("hz_system_loader_wanted"),
    openUrl: (url) => call("hz_system_open_url", { url }),
  },
  staff: {
    overview: () => call("hz_staff_overview"),
    versionFiles: (id) => call("hz_staff_version_files", { id }),
    team: () => call("hz_staff_team"),
    setRole: (handle, role, reason) => call("hz_staff_set_role", { handle, role, reason }),
    suspend: (handle, reason, lift) => call("hz_staff_suspend", { handle, reason, lift }),
    galleries: () => call("hz_staff_galleries"),
    galleryImage: (id) => call("hz_staff_gallery_image", { id }),
    decideGallery: (ident, action, message) => call("hz_staff_gallery_decide", { ident, action, message }),
    markAdult: (ident, adult, reason) => call("hz_staff_mark_adult", { ident, adult, reason }),
    fixBirth: (handle, year, month, reason) => call("hz_staff_fix_birth", { handle, year, month, reason }),
    log: (actor, action, before) => call("hz_staff_log", { actor, action, before }),
    decide: (kind, id, approve, message) => call("hz_staff_decide", { kind, id, approve, message }),
  },
  on<E extends keyof Events>(event: E, handler: (payload: Events[E]) => void): Unsubscribe {
    const pending = listen<Events[E]>(`hz://${event}`, (e) => handler(e.payload));
    return () => void pending.then((off) => off());
  },
};
