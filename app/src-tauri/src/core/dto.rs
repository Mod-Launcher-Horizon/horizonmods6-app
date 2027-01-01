//! Wire types for the UI. Field names and shapes mirror `app/ui/src/ipc/contract.ts` (camelCase).
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GameInstall {
    pub id: String,
    pub store: String,
    pub path: String,
    pub build: Option<String>,
    /// The game icon (PNG data URL) read from its executable.
    pub icon: Option<String>,
    /// The Xbox Series build, which needs a port or launcher to start on a PC.
    pub console_build: bool,
    /// The game cannot start by itself on this PC: it needs a port, a launcher or a mod loader.
    pub needs_launcher: bool,
}

/// What the website's confirm page needs: the one-time `code` for its address, and `match`, the short number (like "12 34") the page
/// shows too. The person continues there only if both show the same number, so a confirm link someone else sent is not mistaken for
/// this one. None when the server sends no number.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ConfirmCode {
    pub code: String,
    #[serde(rename = "match")]
    pub match_number: Option<String>,
}

/// A message the launcher left for the person: a mod switched off, an interrupted launch rolled back, saves not copied.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LocalNotice {
    pub id: i64,
    /// recovery, loader, ports, saves, deeplink, revoked
    pub kind: String,
    pub body: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum AtlasState {
    Verified,
    Cached,
    Stale,
    UnknownBuild,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GameStatus {
    pub installs: Vec<GameInstall>,
    pub active_id: Option<String>,
    pub atlas: AtlasState,
    pub atlas_issued_at: Option<String>,
    pub running: bool,
    pub drift: bool,
    /// Mod files are in the game folder now, also while the game is closed.
    pub mods_placed: bool,
    pub hooks: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Compat {
    Compatible,
    NeedsUpdate,
    Incompatible,
    Unknown,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Tunable {
    pub key: String,
    pub label: String,
    pub kind: &'static str,
    pub value: Value,
    /// What a "choice" can be set to; empty for the other kinds.
    pub choices: Vec<String>,
    /// The lowest and highest value of a "number".
    pub range: Option<[f64; 2]>,
}

/// A needed mod that is on in a version outside the range its dependent accepts.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct NeedsOther {
    pub ident: String,
    pub have: String,
    pub range: String,
}

/// What Windows Defender said about one file.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    pub clean: bool,
    pub detail: String,
}

/// The SHA-256 of a file the person picked, to compare with the one its author published.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FileHash {
    pub sha256: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LibraryMod {
    pub ident: String,
    pub title: String,
    pub owner: String,
    pub topic: String,
    pub class: String,
    pub rev: String,
    /// When the newest version kept here was added (Unix seconds); 0 when that is not known.
    pub added_at: i64,
    pub other_revs: Vec<String>,
    /// Installed versions that were revoked, so they cannot be chosen.
    pub revoked_revs: Vec<String>,
    pub pinned_rev: Option<String>,
    pub enabled: bool,
    pub compat: Compat,
    pub scan: &'static str,
    pub verified_creator: bool,
    pub blurb: String,
    /// Bytes the kept copies of this mod take on disk, every installed version.
    pub size: u64,
    pub needs: Vec<String>,
    /// Needed mods that are on, but in a version this one does not accept: the launch is refused.
    pub needs_other: Vec<NeedsOther>,
    pub clashes: Vec<String>,
    pub files: Vec<String>,
    pub load_after: Vec<String>,
    pub tunables: Vec<Tunable>,
    /// Set when this computer's graphics card or system is not what the pack was made for.
    pub host_note: Option<String>,
    /// A mod loader: the pack says how to start the game.
    pub starts_game: bool,
    /// The file of the pack that is started instead of the game, for a mod loader.
    pub starts_with: Option<String>,
    /// The files kept for this mod are gone or unreadable: Repair downloads them again.
    pub damaged: bool,
    /// "reviewed": exactly a release moderators approved (in the signed index); "unreviewed": not one (a file from
    /// elsewhere, or changed), or no verified index is loaded yet; "unknown": this build does without the index.
    pub review: &'static str,
    /// Why moderators revoked this release; a revoked mod stays switched off.
    pub revoked: Option<String>,
    /// Its creator (or staff) withdrew this release: it keeps working but is no longer offered.
    pub withdrawn: bool,
    /// For a withdrawn release: the newest version still offered, if any (it may be older).
    pub offered_rev: Option<String>,
    /// What this mod needs that HorizonMods does not offer, from its own pack.json: also after an update or an install from a file.
    pub external_needs: Vec<hz_pack::manifest::ExternalNeed>,
    /// The pack holds native code (a DLL, ASI plugin or program).
    pub native_code: bool,
    /// A launch was refused because this reviewed release's code changed on disk: Repair downloads it again.
    pub code_changed: bool,
    /// SPDX licence of the installed release.
    pub licence: String,
    /// What the code may do (schema 2): hook, memory.read, memory.write, frame, menu.
    pub permissions: Vec<String>,
    /// What the mod does that players should know (schema 2), by name: menu, spawns, playerState, economy, network.
    pub features: Vec<String>,
}

/// The signed index of reviewed releases, as the app sees it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct IndexStatus {
    /// This build has index keys. When false nothing below applies.
    pub enabled: bool,
    /// "off", "missing" (never fetched), "fresh", "stale" (not refreshed for a day) or "expired" (installs and updates paused).
    pub state: &'static str,
    pub seq: Option<u64>,
    pub fetched_at: Option<String>,
}

/// One of your own shared codes, as the list of them shows it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SharedCode {
    pub code: String,
    pub title: String,
    /// The names of the mods in it.
    pub mods: Vec<String>,
}

/// A loadout shared as a bundle: its code and link, and what is in it and what is not.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SharedLoadout {
    pub code: String,
    pub link: String,
    /// The names of the mods in it, in loadout order.
    pub shared: Vec<String>,
    pub left_out: Vec<LeftOut>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LeftOut {
    pub title: String,
    pub why: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Loadout {
    pub id: String,
    pub name: String,
    pub active: bool,
    /// Mods it turns on that are installed (the ones a launch deploys).
    pub enabled_count: usize,
    pub updated_at: String,
    /// Mods it turns on that aren't installed: a launch leaves them out until they are.
    pub missing: Vec<String>,
    /// Pinned versions that were revoked ("ident rev"): not used, the newest safe version runs instead.
    pub revoked_pins: Vec<String>,
    /// Only after an import: pins on revoked versions that were dropped ("ident rev (reason)").
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dropped_pins: Vec<String>,
    /// Only after an import: mods whose saved options could not be checked, so they start with their own defaults.
    pub dropped_options: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Clash {
    pub kind: &'static str,
    pub idents: Vec<String>,
    pub files: Vec<String>,
    pub winner: Option<String>,
    pub explanation: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SequenceState {
    pub order: Vec<String>,
    pub locked: Vec<String>,
    pub clashes: Vec<Clash>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LaunchMode {
    Modded,
    Stock,
    Safe,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Overwrite {
    pub path: String,
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ApplyPreview {
    pub mode: LaunchMode,
    pub files_to_write: usize,
    pub files_to_restore: usize,
    pub overwrites: Vec<Overwrite>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LaunchPhase {
    Idle,
    Applying,
    Verifying,
    Starting,
    Running,
    Bisecting,
    Failed,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LaunchState {
    pub phase: LaunchPhase,
    pub mode: Option<LaunchMode>,
    pub message: String,
    pub suspect: Option<String>,
}

impl LaunchState {
    pub fn idle(message: impl Into<String>) -> Self {
        Self { phase: LaunchPhase::Idle, mode: None, message: message.into(), suspect: None }
    }
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TransferState {
    Queued,
    Active,
    Paused,
    Verifying,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Transfer {
    pub id: String,
    pub ident: String,
    pub rev: String,
    pub state: TransferState,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub bytes_per_sec: u64,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum UpdatePolicy {
    Auto,
    #[default]
    Notify,
    Never,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ModUpdate {
    pub ident: String,
    pub from: String,
    pub to: String,
    pub policy: UpdatePolicy,
    pub compatible: bool,
}

/// A mod that needs another one, and the versions of it that it accepts.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RefusedBy {
    pub ident: String,
    pub range: String,
}

/// An update that waits for the person's word: neither "Update all" nor "Update automatically" takes it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HeldUpdate {
    pub ident: String,
    pub to: String,
    /// The new version contains a DLL or program and no installed version does.
    pub adds_code: bool,
    /// The version the person pinned, which the game keeps using.
    pub pinned_rev: Option<String>,
    /// Switched-on mods that do not accept the new version: with it, the launch is refused.
    pub refused_by: Vec<RefusedBy>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct AppUpdate {
    pub current: String,
    pub available: Option<String>,
    pub forced: bool,
    /// The update server could not be asked, or its answer was refused.
    pub failed: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateReport {
    pub checked_at: String,
    pub mods: Vec<ModUpdate>,
    pub app: AppUpdate,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum DeployMethod {
    /// "symlink" was offered once and never did anything else than this.
    #[default]
    #[serde(alias = "symlink")]
    Hardlink,
    Copy,
}

/// What is persisted; `dataDir` is derived and never stored.
/// Older versions also saved `channel`, `telemetry` and `crashReports`, which did nothing. A saved `crashReports: true` was
/// the default and not the player's choice, so real reporting needs a new name.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct StoredSettings {
    pub deploy: DeployMethod,
    pub nsfw: bool,
    pub streamer_mode: bool,
    pub update_policy: UpdatePolicy,
    pub onboarded: bool,
    /// Closing the window leaves the launcher running, with a tray icon and system notifications.
    pub background: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub data_dir: String,
    #[serde(flatten)]
    pub stored: StoredSettings,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    pub deploy: Option<DeployMethod>,
    pub nsfw: Option<bool>,
    pub streamer_mode: Option<bool>,
    pub update_policy: Option<UpdatePolicy>,
    pub onboarded: Option<bool>,
    pub background: Option<bool>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Account {
    Guest,
    #[serde(rename_all = "camelCase")]
    Member {
        handle: String,
        offline_until: Option<String>,
        /// The server refuses this account's requests (a moderator suspended it). Playing and installed mods still work.
        #[serde(default)]
        suspended: bool,
    },
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WorkshopStatus {
    Uploading,
    Processing,
    InReview,
    Published,
    ChangesRequested,
    Rejected,
    /// Was out or waiting and is no longer offered: its creator or moderators took it back.
    Withdrawn,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkshopVersion {
    pub rev: String,
    pub channel: String,
    pub status: WorkshopStatus,
    pub note: Option<String>,
    pub at: String,
    pub size: u64,
    pub downloads: u64,
    /// The automatic release checks: none, queued, running, passed, failed or error.
    pub checks: String,
    /// Disabled on every machine by an approved revocation.
    pub revoked: bool,
    /// The changelog players read; none when the server did not say (then it cannot be edited).
    pub changelog: Option<String>,
    /// A changed changelog waiting for a moderator.
    pub pending_changelog: Option<String>,
    /// Why a moderator turned down the last change, until a new one is sent.
    pub changelog_rejected: Option<String>,
    /// The game builds it works with: from its pack, and those its creator added since.
    pub builds: Vec<String>,
    /// The ones added since, which can be taken back.
    pub also_builds: Vec<String>,
}

/// A commit of the creator's local repository that is on its upstream branch (pushed), to publish a pack from.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PushedCommit {
    pub sha: String,
    pub subject: String,
    pub at: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkshopProject {
    pub id: String,
    pub ident: String,
    pub title: String,
    pub folder: Option<String>,
    pub versions: Vec<WorkshopVersion>,
    /// Marked 18+ on the server.
    pub adult: bool,
    /// Hidden from the site by its creator; installed copies are not affected.
    pub hidden: bool,
    /// The creator closed comments under it.
    pub comments_off: bool,
    /// Comments by others since the creator last read them, and bug reports nobody marked fixed.
    pub new_comments: u64,
    pub open_bugs: u64,
    /// The approved mod page text players read now; none when the server did not say.
    pub description: Option<String>,
    /// A new mod page text sent to the server and waiting for a moderator; players still read the approved one.
    pub pending_description: Option<String>,
    /// Why a moderator turned down the last text sent, until a new one is sent.
    pub description_rejected: Option<String>,
    /// A version of it was published at some point (it may be withdrawn since) and the server reviews deletions, so deleting it goes through a moderator.
    pub released: bool,
    /// The creator's last request to delete the mod, while it waits or after it was turned down.
    pub deletion: Option<Deletion>,
}

/// Players could get the mod, so a moderator decides about deleting it. `status` is requested or rejected; `message` is the moderator's reason.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Deletion {
    pub status: String,
    pub at: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FolderScan {
    pub folder: String,
    pub files: Vec<String>,
    /// Links in the folder. A pack cannot hold any, so they are left out.
    pub links: Vec<String>,
    pub draft: Value,
    /// PNG and JPEG files in the folder (paths relative to it), for the screenshot picker.
    pub images: Vec<ImageFile>,
    /// How many more pictures there are than `images` lists.
    pub more_images: usize,
    /// The GitHub, GitLab, Codeberg or Radicle repository the folder belongs to, when it could be told.
    pub repo: Option<RepoRef>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ImageFile {
    pub path: String,
    pub size: u64,
}

/// `kind` is "github", "gitlab", "codeberg" or "radicle"; `name` is owner/repo, a GitLab project path (group/sub/project) or the rad: id; `prefix` is where the chosen folder sits inside the repository ("" for its root, else "dir/sub/").
#[derive(Debug, Clone, Serialize)]
pub struct RepoRef {
    pub kind: String,
    pub name: String,
    pub prefix: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BuiltPack {
    pub path: String,
    pub size: u64,
    pub sha256: String,
    pub file_count: usize,
    /// Where the pack was also saved inside your repository (like packs/x-1.0.0.hzpack), when the folder is a local repository.
    pub repo_path: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishRequest {
    pub project_id: String,
    pub pack_path: String,
    pub channel: String,
    pub changelog: String,
    /// Which of the creator's verified repositories the pack is in; only needed when there are several.
    #[serde(default)]
    pub repo: Option<String>,
    /// The full commit sha to publish from; absent = the repository's latest commit.
    #[serde(default)]
    pub commit: Option<String>,
}
