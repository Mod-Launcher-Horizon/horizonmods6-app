// The only surface the UI uses to talk to the desktop shell. Three implementations:
// MockBackend (dev/tests), TauriBackend (invoke), and nothing else. Command names: see docs.md.
import type { Discover, ModDetail, ModSummary, PackClass, SearchQuery, SearchResult } from "@horizon/contracts";

export type Unsubscribe = () => void;
export type ReleaseChannel = "release" | "beta" | "alpha";

// ---- game ----
export type Store = "steam" | "epic" | "publisher" | "manual";
export type AtlasState = "verified" | "cached" | "stale" | "unknown-build";
export type GameInstall = { id: string; store: Store; path: string; build: string | null; icon: string | null; consoleBuild: boolean; /** The game cannot start by itself on this PC: it needs a port, a launcher or a mod loader. */ needsLauncher?: boolean };
export type GameStatus = {
  installs: GameInstall[];
  activeId: string | null;
  atlas: AtlasState;
  atlasIssuedAt: string | null;
  running: boolean;
  /** Files changed outside the Ledger since the last apply. */
  drift: boolean;
  /** Mod files are in the game folder now, also while the game is closed. */
  modsPlaced?: boolean;
  /** Hook (loader) ids the Atlas declares for the active build; rendered, never hardcoded. */
  hooks: string[];
};

// ---- library ----
export type Compat = "compatible" | "needs-update" | "incompatible" | "unknown";
/** "clean": exactly a release that was scanned and approved before it was published. Any other copy is "unscanned". */
export type ScanState = "clean" | "unscanned";
export type Tunable = { key: string; label: string; kind: "toggle" | "number" | "choice"; value: boolean | number | string; choices?: string[]; /** Lowest and highest value of a number. */ range?: [number, number] | null };
export type LibraryMod = {
  ident: string;
  title: string;
  owner: string;
  /** Primary topic, shown as the mod type in lists. */
  topic: string;
  class: PackClass;
  rev: string;
  /** Other installed revisions, newest first, usable for rollback. */
  otherRevs: string[];
  /** Installed versions that were revoked: they cannot be chosen. */
  revokedRevs?: string[];
  pinnedRev: string | null;
  enabled: boolean;
  compat: Compat;
  /** When it was added here (Unix seconds); 0 or absent when that is not known. */
  addedAt?: number;
  scan: ScanState;
  verifiedCreator: boolean;
  blurb: string;
  /** Bytes the kept copies of this mod take on disk, every installed version. */
  size: number;
  needs: string[];
  /** Needed mods that are on in a version this one does not accept; the launch is refused. */
  needsOther?: { ident: string; have: string; range: string }[];
  clashes: string[];
  /** Relative game paths the mod writes; the Sequence uses them to explain clashes. */
  files: string[];
  loadAfter: string[];
  tunables: Tunable[];
  /** Set when this computer's graphics card or system is not what the pack was made for. A warning, never a block. */
  hostNote: string | null;
  /** A mod loader: the pack says how to start the game. */
  startsGame: boolean;
  /** The file of the pack that is started instead of the game, for a mod loader. */
  startsWith?: string | null;
  /** The kept files are gone or unreadable; `library.repair` downloads them again. */
  damaged: boolean;
  /** "reviewed": exactly a release moderators approved (signed index); "unreviewed": not one, or no verified index loaded yet; "unknown": this build does without the index. */
  review?: "reviewed" | "unreviewed" | "unknown";
  /** Why moderators revoked this release. A revoked mod stays switched off. */
  revoked?: string | null;
  /** The pack holds a DLL, ASI plugin or program. */
  nativeCode?: boolean;
  /** A launch was refused because this reviewed release's code changed on disk; `library.repair` downloads it again. */
  codeChanged?: boolean;
  /** Its creator (or staff) withdrew this release: it keeps working but is no longer offered. */
  withdrawn?: boolean;
  /** For a withdrawn release: the newest version still offered, if any (it may be older). */
  offeredRev?: string | null;
  /** SPDX licence of the installed release. */
  licence?: string;
  /** What the code may do (pack.json schema 2): hook, memory.read, memory.write, frame, menu. */
  permissions?: string[];
  /** What the mod does that players should know (schema 2): menu, spawns, playerState, economy, network. */
  features?: string[];
  /** What it needs from outside HorizonMods, as its installed pack says. */
  externalNeeds?: { name: string; url: string; version?: string; note?: string }[];
  /** People who accepted the creator's invitation to help with this mod. */
  coauthors?: string[];
};
/** The signed index of reviewed releases. "expired": new installs and updates are paused until it is refreshed. */
export type IndexStatus = { enabled: boolean; state: "off" | "missing" | "fresh" | "stale" | "expired"; seq: number | null; fetchedAt: string | null };

// ---- loadouts / sequence ----
export type Loadout = {
  id: string; name: string; active: boolean;
  /** Mods it turns on that are installed. */
  enabledCount: number; updatedAt: string;
  /** Mods it turns on that aren't installed (left out of a launch). */
  missing?: string[];
  /** Pinned versions that were revoked ("ident rev"); the newest safe version runs instead. */
  revokedPins?: string[];
  /** Only right after an import: revoked pins that were dropped. */
  droppedPins?: string[];
  /** Only after an import: mods whose saved options could not be checked, so they start with their own. */
  droppedOptions?: string[];
};
export type Clash = {
  kind: "file" | "declared" | "cycle";
  idents: string[];
  files: string[];
  /** Who wins today (file clashes only): the later one in the sequence. */
  winner: string | null;
  explanation: string;
};
export type SequenceState = { order: string[]; locked: string[]; clashes: Clash[] };

// ---- apply / launch ----
export type LaunchMode = "modded" | "stock" | "safe";
export type ApplyPreview = {
  mode: LaunchMode;
  filesToWrite: number;
  filesToRestore: number;
  overwrites: { path: string; from: string; to: string }[];
  warnings: string[];
};
/** A message the launcher left: a mod switched off, an interrupted launch rolled back, saves not copied. */
export type LocalNotice = { id: number; kind: string; body: string; createdAt: string };
export type LaunchPhase = "idle" | "applying" | "verifying" | "starting" | "running" | "bisecting" | "failed";
export type LaunchState = { phase: LaunchPhase; mode: LaunchMode | null; message: string; suspect: string | null };

// ---- transfers ----
export type TransferState = "queued" | "active" | "paused" | "verifying" | "done" | "failed" | "cancelled";
export type Transfer = {
  id: string; ident: string; rev: string; state: TransferState;
  bytesDone: number; bytesTotal: number; bytesPerSec: number; error: string | null;
};

// ---- updates ----
export type UpdatePolicy = "auto" | "notify" | "never";
export type ModUpdate = { ident: string; from: string; to: string; policy: UpdatePolicy; compatible: boolean };
/** An update that waits for the person's word: it brings code for the first time, or the mod is pinned to a version. */
export type HeldUpdate = { ident: string; to: string; addsCode: boolean; pinnedRev: string | null; /** Switched-on mods that do not accept the new version. */ refusedBy?: { ident: string; range: string }[] };
export type UpdateReport = { checkedAt: string; mods: ModUpdate[]; app: { current: string; available: string | null; forced: boolean; /** The update server could not be asked. */ failed?: boolean } };

// ---- settings / account ----
export type DeployMethod = "hardlink" | "copy";
export type Settings = {
  dataDir: string;
  deploy: DeployMethod;
  nsfw: boolean;
  streamerMode: boolean;
  updatePolicy: UpdatePolicy;
  onboarded: boolean;
  /** Closing the window leaves the launcher running (tray icon, system notifications). */
  background?: boolean;
};
/** The automatic release checks (GitHub Actions). "none": not checked (checks are off, or the version predates them). */
export type ReleaseChecks = "none" | "queued" | "running" | "passed" | "failed" | "error";
export type RevocationReason = "malware" | "stolen" | "licence" | "broken" | "withdrawn" | "other";
export type GalleryState = { items: { path: string; status: "in_review" | "published"; commit: string; position: number; n?: number | null; side?: "before" | "after" | "" }[];
  /** Why a moderator turned the last screenshots down or removed them, until new ones are sent. */
  decision?: { action: "rejected" | "removed"; message: string; at: string } | null };
/** The forges whose sign-in the server runs; Radicle is proven with a signed challenge instead. */
export type Forge = "github" | "gitlab" | "codeberg";
export type RepoKind = Forge | "radicle";
export type OwnershipProof = { kind: RepoKind; ref: string; as: string };
export type StaffLevel = "" | "modder" | "admin" | "owner";
export type CreatorStatus = { role: "user" | "creator" | "staff"; level: StaffLevel; /** Every repository the account proved it owns. */ repos: OwnershipProof[]; request: { status: "pending" | "approved" | "rejected"; message: string; link: string; verified: OwnershipProof | null } | null };
/**
 * What the website's confirm page needs. `match` is a short number (like "12 34") the page shows too: the person continues there only if
 * both show the same, so a confirm link someone else sent is not mistaken for this one. null when the server sends none.
 */
export type ConfirmCode = { code: string; match: string | null };
/** adult: 18 or older by the month the account gave. birthSet: it has been given. */
export type SecurityInfo = {
  level: "standard" | "maximum"; downgradeAt: string | null; recoveryCodesLeft: number; confirmedUntil: string | null;
  passkeys: { id: string; name: string; synced: boolean; createdAt: string; lastUsedAt: string | null }[];
  sessions: { id: string; label: string; createdAt: string; lastSeen: string; current: boolean }[];
};
/** Something the HorizonMods team decided about this account or its mods, and what the person asked about it. */
export type TeamDecision = {
  kind: "action" | "release" | "revocation"; ref: string; what: string; reason: string; at: string;
  appeal: { text: string; at: string; status: "open" | "changed" | "kept"; answer: string; answeredAt: string | null } | null;
};
export type AgeStatus = { adult: boolean; birthSet: boolean };
/** What players say about a mod. The text is plain; render it as text. */
/** The fields after `editedAt` are absent from older servers, which have no replies or likes. */
/** Someone who can be mentioned with "@". */
export type Person = { handle: string; avatar: string | null };
export type BugState = "" | "need_info" | "wontfix" | "duplicate";
export type ModComment = { id: string; author: string; /** The writer's picture; absent on a server that does not send it. */ avatar?: string | null; body: string; createdAt: string; editedAt: string | null; likes?: number; liked?: boolean; bug?: boolean; hidden?: boolean; pinned?: boolean; state?: BugState; /** A log, sent only to the writer and the mod's team. */ details?: string; solved?: boolean; fixedIn?: string; removed?: boolean; mentions?: string[]; replies?: ModComment[] };
export type Recommendation = { count: number; mine: boolean; own: boolean };
export type NoticeLevel = "all" | "important" | "off";
/** `mine` and `minutes` are null when signed out; `minutes` is the play time the server knows, `needed` what a rating takes. */
export type RatingState = { average: number | null; count: number; mine: number | null; minutes: number | null; needed: number; /** The signed-in person made this mod. */ own?: boolean };
export type ReportReason = "spam" | "nsfw" | "malware" | "copyright" | "abuse" | "other";

/** A program chosen by the person that starts the game for them; the game's .exe is passed to it last. Empty `exe` = none. */
/** `standalone`: the program starts the game by itself (a port with its own launcher), so the game's file is not added to its arguments. */
/** One copy of the save folder. */
export type SaveCopy = { id: string; at: number; label: string; bytes: number; files: number };
/** `dir` is empty until the person chooses the folder; then snapshots are on. `bytes` is what the folder holds now. Copies are newest first. */
/** A folder that looks like saves. */
export type SaveFolder = { dir: string; changedAt: number; files: number; bytes: number };
export type Saves = { dir: string; keep: number; bytes: number | null; snapshots: SaveCopy[] };
export type Launcher = { exe: string; args: string; standalone: boolean };

/** A community port that lets the game run on a PC, from the short list HorizonMods offers (larp, PengVIn). `nvidia`/`amd` say which cards it supports. */
export type Port = { name: string; authors: string; url: string; nvidia: boolean; amd: boolean; notes: string; installable: boolean; local: boolean; supported: boolean };
export type MyLook = { avatar: string | null; banner: string | null; theme: string; avatarMode: "auto" | "none" | "upload"; bannerMode: "theme" | "upload"; hasFluxerBanner?: boolean; /** A moderator locked the picture, banner and bio, and why. */ locked?: { reason: string } | null };
export type CreatorProfile = { handle: string; name: string; verified: boolean; bio: string; joined: string; role: "user" | "creator" | "moderator" | "admin" | "host"; avatar: string | null; banner: string | null; theme: string; modCount: number; installs: number; followers: number; mods: ModSummary[] };

/** A set of mods somebody shared. `idents` holds only what this person can open. */
/** A loadout shared as a bundle that opens by its code; `shared` and `leftOut` hold mod names. */
export type SharedLoadout = { code: string; link: string; shared: string[]; leftOut: { title: string; why: string }[] };
/** One of your own shared codes; `mods` holds names. */
export type SharedCode = { code: string; title: string; mods: string[] };
export type Bundle = { code: string; title: string; blurb: string; curator: string; idents: string[] };
/** `titles` names the mods of each set by ident. */
export type BundleList = { items: (Bundle & { titles: Record<string, string> })[]; total: number };
/** An alert: a followed creator (or mod) published `ident` (`new`) or released a later version (`update`). */
export type Note = { id: string; kind: "new" | "update"; ident: string; rev: string; title: string; creator: string; createdAt: string; read: boolean };
/** What the team tells this one person: something about their account, or that a report they sent was handled. */
export type Notice = { id: string; kind: string; title: string; body: string; /** The mod it is about, if it is about one. */ ident?: string; /** A reply, mention or like in a bug report. */ bug?: boolean; createdAt: string; read: boolean };
export type Notes = { items: Note[]; unread: number; /** Absent from older servers. */ notices?: Notice[] };

/** A port the person follows: `seen` is the repository's newest commit when they followed it or last updated. */
export type FollowedPort = { name: string; url: string; seen: string };
/** What Install would download. `verified`: a checksum for the file is known, so the download will be checked. */
export type PortPlan = { asset: string; size: number; tag: string; verified: boolean; source: boolean };
/** `launcher` is the installed program, now the launcher. */
/** `name`: what the package calls itself, or the listed port's name. */
export type PortInstalled = { name: string; folder: string; tag: string; launcher: Launcher; note: string };
/** A port the person has installed. `sharesSaves`: its saves are the shared ones. `cacheBytes`: the shader cache HorizonMods keeps for it (null: it keeps its own). `keepsFiles`: its folder belongs to the person and is never deleted. `ownSaves`: where the saves that folder had before are set aside. */
export type InstalledPort = { id: string; name: string; active: boolean; sharesSaves: boolean; cacheBytes: number | null; folder: string; keepsFiles: boolean; ownSaves?: string | null };
export type PortUpdate = { name: string; url: string; installable: boolean };
export type PortList = { gpu: { nvidia: boolean; amd: boolean; names: string[] }; items: Port[]; supportedNames: string[] };

export type Account = { kind: "guest" } | { kind: "member"; handle: string; offlineUntil: string | null; /** The server refuses this account's requests. */ suspended?: boolean };

// ---- workshop ----
export type WorkshopStatus = "uploading" | "processing" | "in_review" | "published" | "changes_requested" | "rejected" | "withdrawn";
/** A token a script or CI sends new versions of one mod with. The token itself is only in the answer that made it. */
export type PublishToken = { id: string; name: string; createdAt: string; expiresAt: string; lastUsedAt: string | null };
export type WorkshopVersion = {
  rev: string; channel: ReleaseChannel; status: WorkshopStatus; note: string | null; at: string; size: number; downloads: number;
  /** The automatic release checks; absent from older builds of the app. */ checks?: ReleaseChecks;
  /** Disabled on every machine by an approved revocation. */ revoked?: boolean;
  /** The game builds it works with: from its pack, and those its creator added since. */ builds?: string[];
  /** The ones added since, which can be taken back. */ alsoBuilds?: string[];
  /** The changelog players read; null or absent when the server cannot take a change. */
  changelog?: string | null;
  /** A changed changelog waiting for a moderator. */ pendingChangelog?: string | null;
  /** Why a moderator turned down the last change. */ changelogRejected?: string | null;
};
/** A pushed commit of the creator's local repository, to publish a pack from. */
export type PushedCommit = { sha: string; subject: string; at: string };
export type WorkshopProject = {
  id: string; ident: string; title: string; folder: string | null; versions: WorkshopVersion[]; adult: boolean; hidden: boolean;
  /** A new mod page text waiting for a moderator; players still read the approved one. */
  pendingDescription: string | null;
  /** The approved mod page text players read now; absent when the server did not say. */
  description?: string | null;
  /** Why a moderator turned down the last text sent, until a new one is sent. */
  descriptionRejected: string | null;
  /** The creator closed comments under it; absent when the server did not say. */
  commentsOff?: boolean;
  /** Comments by others since the creator last read them, and bug reports nobody marked fixed. */
  newComments?: number;
  openBugs?: number;
  /** Published at some point, even if withdrawn since: deleting it goes through a moderator. */
  released?: boolean;
  /** Set while a request to delete the mod waits for a moderator, or after it was turned down (`message` says why). */
  deletion?: { status: "requested" | "rejected"; at: string; message: string } | null;
};
/** A mod's own numbers. `days` are the last 180 UTC days, today last; `stars` counts ratings of 1 to 5 stars. */
export type ModStats = {
  days: { day: string; count: number }[];
  downloads: number;
  versions: { rev: string; channel: string; status: string; downloads: number; publishedAt: string | null }[];
  followers: number;
  /** Absent from a server without them. */
  recommends?: number;
  comments?: number;
  openBugs?: number;
  /** Followers there now who began in the last 30 or 90 days. */
  newFollowers: { d30: number; d90: number };
  /** `recent`: ratings given or changed in the last 30 or 90 days. */
  rating: { average: number | null; count: number; stars: number[]; recent: { d30: number; d90: number } };
};
/** A comment somebody else left under one of your mods. */
/** Someone else's mod you help with; the text comes once you accepted. */
export type TeamMod = { ident: string; title: string; accepted: boolean; description?: string; pendingDescription?: string | null; descriptionRejected?: string | null; newComments?: number; openBugs?: number };
/** `prefix` is where the chosen folder sits inside its repository ("" for the root, else "dir/sub/"). */
export type RepoRef = { kind: RepoKind; name: string; prefix: string };
export type ImageFile = { path: string; size: number };
export type FolderScan = { folder: string; files: string[]; /** Links in the folder; a pack cannot hold any, so they are left out. */ links?: string[]; draft: unknown; images: ImageFile[]; /** How many pictures `images` does not list. */ moreImages?: number; repo: RepoRef | null };
/** `repoPath` is set when the pack was also saved inside your local repository (like packs/x-1.0.0.hzpack). */
export type BuiltPack = { path: string; size: number; sha256: string; fileCount: number; repoPath: string | null };
export type PublishRequest = { projectId: string; packPath: string; channel: ReleaseChannel; changelog: string; /** The verified repository holding the pack; only needed when there are several. */ repo?: string; /** The full commit sha to publish from; absent = the latest commit. */ commit?: string };

// ---- events ----
export type Events = {
  /** What the Garage shows about installed mods may have changed (a new index of reviewed releases): read the library again. */
  library: null;
  transfers: Transfer[];
  /** How much of the port being installed has been downloaded. */
  portInstall: { done: number; total: number };
  /** How much of the app's own update has been downloaded; `total` is 0 when unknown. */
  appUpdate: { done: number; total: number };
  game: GameStatus;
  launch: LaunchState;
  workshop: WorkshopProject[];
  online: boolean;
  account: Account;
  /** A horizon:// link the app was opened with. Only what the screens act on is listed. */
  deeplink: { kind: string; ident?: string; code?: string };
};

export interface Backend {
  game: {
    status(): Promise<GameStatus>;
    rescan(): Promise<GameStatus>;
    selectInstall(id: string): Promise<GameStatus>;
    addFolder(path: string): Promise<GameStatus>;
    /** Takes a folder that was added by hand off the list, with its loadouts. The mods in it are taken out first. */
    removeInstall(id: string): Promise<GameStatus>;
    /** The game's banner image (data URL) found in the active install's folder, if any. */
    hero(): Promise<string | null>;
  };
  library: {
    list(): Promise<LibraryMod[]>;
    installFromFile(path: string): Promise<LibraryMod>;
    /** Installs placeholder mods that are missing; resolves with how many were added. */
    demoSeed(): Promise<number>;
    uninstall(ident: string): Promise<void>;
    /** Downloads the files of a platform mod again (checked against the server's hash). */
    repair(ident: string): Promise<Transfer>;
    setEnabled(ident: string, enabled: boolean): Promise<void>;
    pinVersion(ident: string, rev: string | null): Promise<void>;
    setTunable(ident: string, key: string, value: boolean | number | string): Promise<void>;
  };
  catalog: {
    discover(): Promise<Discover>;
    /** A creator's public profile; rejects for a person who is not a creator. */
    creator(handle: string): Promise<CreatorProfile>;
    /** The creators and mods the signed-in person follows. */
    following(): Promise<{ creators: string[]; mods: string[] }>;
    /** A creator by handle, or one mod by "owner/name". */
    follow(target: string): Promise<void>;
    unfollow(target: string): Promise<void>;
    /** A shared set of mods by its 6-character code; rejects when there is none (or it is not for this person). */
    bundles(page: number): Promise<BundleList>;
    bundle(code: string): Promise<Bundle>;
    /** Releases from followed creators, newest first. Needs a sign-in. */
    notes(): Promise<Notes>;
    /** Marks alerts read; no ids marks all. */
    notesRead(ids?: string[]): Promise<void>;
    search(query: Partial<SearchQuery>): Promise<SearchResult>;
    detail(ident: string): Promise<ModDetail>;
    /** The newest offered version of a needed mod that lies in all these ranges and, if it can, in what the switched-on mods accept; null when there is none. */
    fitting(ident: string, ranges: string[]): Promise<string | null>;
    /** Screenshot sources of a mod, ready for an image tag. Empty when it has none. */
    /** `limit` is for a tile, which only needs the first picture. */
    gallery(ident: string, limit?: number): Promise<string[]>;
    rating(ident: string): Promise<RatingState>;
    /** Refused until the player has had the mod applied in a running game for `needed` minutes. */
    rate(ident: string, stars: number): Promise<{ stars: number; average: number; count: number }>;
    /** Newest first, a page at a time; `next` is the page with older ones, or null. */
    comments(ident: string, page?: number, bugs?: boolean): Promise<{ items: ModComment[]; next: number | null; closed?: boolean; canSolve?: boolean; counts?: { comments: number; openBugs: number } }>;
    /** Names that start with `q` (two letters or more). Signed-in people only. */
    people(q: string): Promise<Person[]>;
    /** With `parent`, a reply to that comment. */
    addComment(ident: string, body: string, parent?: string, bug?: boolean, details?: string): Promise<ModComment>;
    /** What a mod's creator or co-author does to a comment under it. */
    markComment(id: string, what: "hidden" | "pinned" | "state", value: boolean | BugState): Promise<void>;
    /** A bug report fixed, or open again: for the mod's creator and co-authors. */
    solveComment(id: string, solved: boolean, rev?: string): Promise<void>;
    likeComment(id: string, on: boolean): Promise<{ likes: number; liked: boolean }>;
    /** Without `on`, only reads. */
    recommend(ident: string, on?: boolean): Promise<Recommendation>;
    /** Without `level`, only reads. */
    noticeLevel(level?: NoticeLevel): Promise<{ level: NoticeLevel }>;
    /** Your own comment. */
    editComment(id: string, body: string): Promise<{ id: string; body: string; editedAt: string }>;
    /** Your own comment. */
    deleteComment(id: string): Promise<void>;
    report(kind: "comment" | "mod" | "bundle" | "user", target: string, reason: ReportReason, detail: string): Promise<void>;
    /** Queues a transfer; the mod never installs silently. */
    install(ident: string, rev?: string): Promise<Transfer>;
  };
  loadouts: {
    list(): Promise<Loadout[]>;
    create(name: string): Promise<Loadout>;
    rename(id: string, name: string): Promise<Loadout>;
    duplicate(id: string): Promise<Loadout>;
    remove(id: string): Promise<void>;
    activate(id: string): Promise<void>;
    exportTo(id: string, path: string): Promise<void>;
    importFrom(path: string): Promise<Loadout>;
    /** Shares the mods that are on as a code; needs a sign-in. */
    share(id: string): Promise<SharedLoadout>;
    unshare(code: string): Promise<void>;
    /** The codes you shared and have not taken back. */
    shared(): Promise<SharedCode[]>;
    /** A new loadout with these mods switched on (not switched to); those not installed are listed as missing. */
    from(name: string, idents: string[]): Promise<Loadout>;
  };
  sequence: {
    get(): Promise<SequenceState>;
    set(order: string[], locked: string[]): Promise<SequenceState>;
    autoSort(): Promise<SequenceState>;
  };
  apply: {
    preview(mode: LaunchMode): Promise<ApplyPreview>;
    launch(mode: LaunchMode): Promise<void>;
    /** Must work with a damaged database and without sign-in. */
    /** What could not be put back, in plain sentences; empty when the game is stock. */
    resetToStock(): Promise<string[]>;
    launchState(): Promise<LaunchState>;
  };
  transfers: {
    list(): Promise<Transfer[]>;
    pause(id: string): Promise<void>;
    resume(id: string): Promise<void>;
    cancel(id: string): Promise<void>;
  };
  updates: {
    /** The signed index of reviewed releases, and fetching it again. */
    indexStatus(): Promise<IndexStatus>;
    refreshIndex(): Promise<IndexStatus>;
    check(): Promise<UpdateReport>;
    /** Refused for a held update, so "Update all" never takes one. */
    applyMod(ident: string): Promise<Transfer>;
    held(): Promise<HeldUpdate[]>;
    /** After the person said yes. Unpins the mod, so the new version is used. */
    applyHeld(ident: string): Promise<Transfer>;
    applyApp(): Promise<void>;
    setPolicy(ident: string, policy: UpdatePolicy): Promise<void>;
  };
  settings: {
    get(): Promise<Settings>;
    update(patch: Partial<Settings>): Promise<Settings>;
  };
  account: {
    get(): Promise<Account>;
    /** Opens the browser to sign in with Fluxer. The account arrives later on the "account" event. */
    signIn(): Promise<Account>;
    signOut(): Promise<Account>;
    /** Ends the account's sessions on every device, then signs out here. On a Maximum account this first needs a passkey check (see confirmCode). */
    signOutEverywhere(): Promise<Account>;
    /** Deletes the account for good and signs out here. `handle` is what the person typed to confirm. May need a passkey check, like signOutEverywhere. */
    deleteAccount(handle: string): Promise<Account>;
    /** The account's security as the server has it. Passkeys are managed on the website only. */
    security(): Promise<SecurityInfo>;
    /** What the team decided about this account and its mods, newest first. */
    decisions(): Promise<TeamDecision[]>;
    /** Asks the team to look at one of them again: once per decision, 10 to 2000 characters, read by admins only. */
    appeal(kind: TeamDecision["kind"], ref: string, text: string): Promise<void>;
    /** Ends one of the other sign-ins of this account. */
    endSession(id: string): Promise<void>;
    /** A one-time code for the website's confirm page: the passkey is checked there and this app's sign-in then counts as confirmed for 5 minutes. */
    confirmCode(): Promise<ConfirmCode>;
    /** The one line on the public profile (up to 160 characters); returns what was saved. */
    setBio(bio: string): Promise<string>;
    /** How the profile looks to others, with the source each image uses. */
    look(): Promise<MyLook>;
    /** Sends an own picture or banner (base64 of a PNG, JPEG or WebP the UI already shrank). Creators only. */
    setImage(kind: "avatar" | "banner", data: string): Promise<MyLook>;
    removeImage(kind: "avatar" | "banner"): Promise<MyLook>;
    /** Picture source (auto: Fluxer picture, none: letter, upload), banner source (theme, upload) and banner theme (t1 to t12, "" for the default). Own images are sent from the website. */
    setLook(change: { avatar?: "auto" | "none" | "upload"; banner?: "theme" | "upload" | "fluxer"; theme?: string }): Promise<MyLook>;
    /** Whether this account has given a date of birth, and whether it makes them 18 or older. Guests are not asked. */
    age(): Promise<AgeStatus>;
    /** Given once, right after signing in. Only the month and year are kept. */
    setBirth(year: number, month: number): Promise<AgeStatus>;
  };
  workshop: {
    projects(): Promise<WorkshopProject[]>;
    createProject(title: string, ident: string, adult?: boolean): Promise<WorkshopProject>;
    /** Marks one of your mods 18+. Only a moderator can take the mark off. */
    markAdult(ident: string): Promise<void>;
    /** Deletes one of your mods. Once players could get it, this asks a moderator instead: true while that waits. Copies people already installed keep working. */
    deleteProject(ident: string, reason?: string): Promise<boolean>;
    /** Takes back a request to delete a mod that no moderator has decided. */
    keepProject(ident: string): Promise<void>;
    /** Withdraws one of your versions (published or in review): it stops downloading at once, and players see the reason. */
    withdrawVersion(ident: string, rev: string, reason: string): Promise<void>;
    /** A version still in review or sent back for changes: removed with its stored pack, and its number is free again. */
    deleteVersion(ident: string, rev: string): Promise<void>;
    /** Hides your mod from the site, search and downloads, or shows it again. Copies people installed are not affected. */
    setHidden(ident: string, hidden: boolean): Promise<void>;
    /** The screenshots of one of your mods as the server has them. */
    gallery(ident: string): Promise<GalleryState>;
    /** Sends up to five PNG or JPEG paths of your verified repository for review. The server reads the files itself. */
    /** `repo`: which verified repository the images come from; only needed when there are several. */
    setGallery(ident: string, paths: string[], repo?: string, pairs?: [number, number][]): Promise<void>;
    /** Takes every screenshot down, published and waiting. */
    clearGallery(ident: string): Promise<void>;
    /** Names of creators, to suggest one to invite. */
    creators(): Promise<string[]>;
    scanFolder(folder: string): Promise<FolderScan>;
    /** One PNG or JPEG of the chosen folder (up to 2 MiB) for the screenshot picker and the live preview. */
    image(folder: string, path: string): Promise<{ mime: string; data: string }>;
    /** Subjects of the latest commits of the folder's repository (newest first), for writing a changelog. */
    recentCommits(folder: string): Promise<string[]>;
    /** Whether `path` in that pushed commit (the latest when null) is the very pack at `built`; null when git cannot tell. */
    packPushed(folder: string, commit: string | null, path: string, built: string): Promise<boolean | null>;
    /** Pushed commits of the folder's repository, newest first. */
    pushedCommits(folder: string): Promise<PushedCommit[]>;
    /** The long description on the mod's page. */
    setDescription(ident: string, text: string): Promise<void>;
    setComments(ident: string, off: boolean): Promise<void>;
    /** A new changelog of your published version; players read it once a moderator approved it. */
    setChangelog(ident: string, rev: string, changelog: string): Promise<void>;
    /** Says your published version also works on a newer game build, or takes that back. */
    setWorks(ident: string, rev: string, build: string, works: boolean): Promise<void>;
    /** You have read the comments of a mod you own or co-author. */
    commentsSeen(ident: string): Promise<void>;
    /** The publish tokens of your own mod, without the tokens themselves. */
    tokens(ident: string): Promise<PublishToken[]>;
    /** Makes a publish token that lasts `days` (90 at most). `token` is shown once; nothing keeps it. */
    createToken(ident: string, name: string, days: number): Promise<PublishToken & { token: string }>;
    revokeToken(ident: string, id: string): Promise<void>;
    /** The co-authors of your own mod. */
    team(ident: string): Promise<{ handle: string; accepted: boolean }[]>;
    setTeam(ident: string, handle: string, on: boolean): Promise<void>;
    /** Other people's mods you were invited to help with. */
    invitations(): Promise<TeamMod[]>;
    answerInvite(ident: string, accept: boolean): Promise<void>;
    setTeamDescription(ident: string, text: string): Promise<void>;
    /** Totals for a mod you own or co-author. */
    stats(ident: string): Promise<ModStats>;
    /** Clones a GitHub, GitLab, Codeberg or Radicle repository with the creator's own git sign-in (private ones work) and scans it like a chosen folder. */
    importRepo(url: string): Promise<FolderScan>;
    /** Role on the server and the latest application for the creator role (publishing needs "creator"). */
    creatorStatus(): Promise<CreatorStatus>;
    applyCreator(about: string, link: string): Promise<CreatorStatus>;
    /** Opens the forge's sign-in in the browser to prove you may publish from the linked repository; re-read the status afterwards. */
    verifyForge(forge: Forge, link?: string): Promise<CreatorStatus>;
    /** Signs a server challenge with the Radicle key on this computer. The passphrase is only needed for encrypted keys and is never stored. */
    verifyRadicle(rid: string, passphrase: string): Promise<CreatorStatus>;
    /** Takes a repository off the verified list. Versions already published from it keep pointing at it. */
    removeRepo(repo: string): Promise<CreatorStatus>;
    /** `exclude`: files and folders (paths inside `folder`) that stay out of the pack. */
    buildPack(folder: string, manifest: unknown, exclude?: string[]): Promise<BuiltPack>;
    publish(req: PublishRequest): Promise<WorkshopProject>;
    /** What the server offers: uploading a pack needs its storage; reading one from your repository does not. */
    capabilities(): Promise<{ packUpload: boolean; repoPacks: boolean }>;
    /** Publishes a pack you committed to one of your verified repositories. `packPath` is its path inside the repository. */
    publishFromRepo(req: PublishRequest): Promise<WorkshopProject>;
  };
  /** Listed only: HorizonMods never downloads or starts a port. */
  ports: {
    list(): Promise<PortList>;
    followed(): Promise<FollowedPort[]>;
    /** Remembers the repository's newest commit as what the person has. Refused for hosts that cannot be checked. */
    follow(name: string, url: string): Promise<FollowedPort[]>;
    unfollow(url: string): Promise<FollowedPort[]>;
    /** The person has updated: the newest commit becomes what they have. */
    markUpdated(url: string): Promise<FollowedPort[]>;
    /** Which .exe of the port's latest release Install would take for this PC, so the person can confirm it. */
    plan(url: string): Promise<PortPlan>;
    /**
     * Downloads that program (a ready-to-run .exe from the port's latest release), checks it against its checksum, keeps it in the
     * HorizonMods folder and sets it as the launcher. Without a checksum it refuses unless `allowUnverified`.
     */
    install(name: string, url: string, allowUnverified: boolean): Promise<PortInstalled>;
    /** Stops the download of the port being installed; `install` then rejects. Too late once the file is here. */
    cancel(): Promise<void>;
    /** A core the person already has, as an unpacked folder or the .zip it came in: any with a horizon-core.json, or larp and its forks. A folder is started in place; a .zip is unpacked into the app's ports folder. `name` is for a package that does not name itself; it may be empty. */
    useFolder(name: string, path: string): Promise<PortInstalled>;
    /** Looks for a copy of a port that can be installed here which the person installed themselves; its program's path, or null. */
    detect(url: string): Promise<string | null>;
    /** Uses that copy in place, with its own settings, shaders and saves. `path` is its program or folder. */
    useExisting(name: string, url: string, path: string): Promise<PortInstalled>;
    /** The ports installed here, and which one starts the game. */
    installed(): Promise<InstalledPort[]>;
    /** Makes another installed port the one that starts the game. Its saves are the same as the others', so the story carries over. Needs the game closed. */
    activate(id: string): Promise<Launcher>;
    /** Takes a port off. Saves always stay. `removeShaders` also deletes the shader cache kept for it; otherwise it waits for a reinstall. `ownSaves` puts back the saves that were set aside when it was added. */
    uninstall(id: string, removeShaders: boolean, ownSaves?: boolean): Promise<InstalledPort[]>;
    /** Followed ports whose repository has newer commits (checked at start). Nothing is downloaded. */
    check(): Promise<PortUpdate[]>;
  };
  launcher: {
    get(): Promise<Launcher>;
    /** An empty `exe` removes the launcher. Refuses a path that is not an existing .exe. */
    set(exe: string, args: string, standalone: boolean): Promise<Launcher>;
  };
  saves: {
    get(): Promise<Saves>;
    /** An empty `dir` turns snapshots off. `keep` is 1 to 20. Refuses a missing folder, a drive root, or HorizonMods' own data. */
    set(dir: string, keep: number): Promise<Saves>;
    /** Folders that look like saves and changed in the last half hour, newest first. Nothing is chosen. */
    find(): Promise<SaveFolder[]>;
    /** The same with no time limit, for someone who arrives with old progress. */
    detect(): Promise<SaveFolder[]>;
    /** Chooses the folder and copies it at once; that copy is never deleted by itself. */
    protect(dir: string): Promise<Saves>;
    /** Keeps a folder or .zip of saves as a copy. The game's folder is not changed. */
    import(path: string): Promise<Saves>;
    /** Writes the saves and every copy into a new folder under `to`, and returns that folder. */
    export(to: string): Promise<string>;
    /** Copies the folder now. */
    snapshot(): Promise<Saves>;
    /** Needs the game closed. Copies the current saves first and changes nothing if that fails. */
    restore(id: string): Promise<Saves>;
    delete(id: string): Promise<Saves>;
  };
  system: {
    pickFolder(): Promise<string | null>;
    /** An empty list of extensions allows any file. */
    pickFile(filters: string[]): Promise<string | null>;
    /** SHA-256 (lowercase hex) and size of any file, to compare with the hash its author published. */
    /** Version, system and the end of the log, to paste into a report. */
    report(): Promise<string>;
    fileHash(path: string): Promise<{ sha256: string; size: number }>;
    isOnline(): Promise<boolean>;
    /** True once after a setup in which the person asked to choose a mod loader. */
    loaderWanted(): Promise<boolean>;
    /** The horizon:// link that started the app, once; null when it was started normally or the link was already taken. */
    pendingLink(): Promise<{ kind: string; ident?: string; code?: string } | null>;
    autostart(): Promise<boolean>;
    setAutostart(on: boolean): Promise<void>;
    /** Opens a web address in the default browser. */
    openUrl(url: string): Promise<void>;
    /** Ends the launcher, also the one left in the tray: not every desktop shows a tray to quit it from. */
    quit(): Promise<void>;
    /** Scans one file with Windows Defender on this PC. Nothing is uploaded or removed. */
    defenderScan(path: string): Promise<{ clean: boolean; detail: string }>;
    /** Messages the launcher left that were not shown yet, oldest first. */
    notices(): Promise<LocalNotice[]>;
    /** Marks messages as shown, so they are not returned again. */
    noticesRead(ids: number[]): Promise<void>;
  };
  on<E extends keyof Events>(event: E, handler: (payload: Events[E]) => void): Unsubscribe;
}
