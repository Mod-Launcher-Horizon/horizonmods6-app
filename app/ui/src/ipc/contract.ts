// The only surface the UI uses to talk to the desktop shell. Three implementations:
// MockBackend (dev/tests), TauriBackend (invoke), and nothing else. Command names: see docs.md.
import type { Discover, ModDetail, ModSummary, PackClass, SearchQuery, SearchResult } from "@horizon/contracts";

export type Unsubscribe = () => void;
export type ReleaseChannel = "release" | "beta" | "alpha";

// ---- game ----
export type Store = "steam" | "epic" | "rockstar" | "manual";
export type AtlasState = "verified" | "cached" | "stale" | "unknown-build";
export type GameInstall = { id: string; store: Store; path: string; build: string | null; icon: string | null; consoleBuild: boolean };
export type GameStatus = {
  installs: GameInstall[];
  activeId: string | null;
  atlas: AtlasState;
  atlasIssuedAt: string | null;
  running: boolean;
  /** Files changed outside the Ledger since the last apply. */
  drift: boolean;
  /** Hook (loader) ids the Atlas declares for the active build; rendered, never hardcoded. */
  hooks: string[];
};

// ---- library ----
export type Compat = "compatible" | "needs-update" | "incompatible" | "unknown";
export type ScanState = "clean" | "pending" | "flagged";
export type Tunable = { key: string; label: string; kind: "toggle" | "number" | "choice"; value: boolean | number | string };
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
  pinnedRev: string | null;
  enabled: boolean;
  compat: Compat;
  scan: ScanState;
  verifiedCreator: boolean;
  blurb: string;
  needs: string[];
  clashes: string[];
  /** Relative game paths the mod writes; the Sequence uses them to explain clashes. */
  files: string[];
  loadAfter: string[];
  tunables: Tunable[];
  /** Set when this computer's graphics card or system is not what the pack was made for. A warning, never a block. */
  hostNote: string | null;
  /** A mod loader: the pack says how to start the game. */
  startsGame: boolean;
  /** The kept files are gone or unreadable; `library.repair` downloads them again. */
  damaged: boolean;
  /** "reviewed": exactly a release moderators approved (signed index); "unreviewed": not one; "unknown": the index is not in use. */
  review?: "reviewed" | "unreviewed" | "unknown";
  /** Why moderators revoked this release. A revoked mod stays switched off. */
  revoked?: string | null;
  /** The pack holds a DLL, ASI plugin or program. */
  nativeCode?: boolean;
  /** A launch was refused because this reviewed release's code changed on disk; `library.repair` downloads it again. */
  codeChanged?: boolean;
  /** SPDX licence of the installed release. */
  licence?: string;
  /** What the code may do (pack.json schema 2): hook, memory.read, memory.write, frame, menu. */
  permissions?: string[];
  /** What the mod does that players should know (schema 2): menu, spawns, playerState, economy, network. */
  features?: string[];
};
/** The signed index of reviewed releases. "expired": new installs and updates are paused until it is refreshed. */
export type IndexStatus = { enabled: boolean; state: "off" | "missing" | "fresh" | "stale" | "expired"; seq: number | null; fetchedAt: string | null };

// ---- loadouts / sequence ----
export type Loadout = { id: string; name: string; active: boolean; enabledCount: number; updatedAt: string };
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
export type UpdateReport = { checkedAt: string; mods: ModUpdate[]; app: { current: string; available: string | null; forced: boolean } };

// ---- settings / account ----
export type DeployMethod = "hardlink" | "copy" | "symlink";
export type AppChannel = "stable" | "beta";
export type Settings = {
  dataDir: string;
  deploy: DeployMethod;
  channel: AppChannel;
  telemetry: boolean;
  crashReports: boolean;
  nsfw: boolean;
  streamerMode: boolean;
  updatePolicy: UpdatePolicy;
  onboarded: boolean;
};
export type StaffApplication = { id: string; handle: string; about: string; link: string; verifiedKind: string; verifiedRef: string; verifiedAs: string; createdAt: string };
export type StaffVersion = { id: string; ident: string; rev: string; channel: string; size: number; sha256: string; createdAt: string; creator: string; approved: number; trusted: boolean; adult: boolean; source?: string; repo?: string; commitSha?: string; path?: string; checks?: ReleaseChecks; checkRun?: string | null };
/** The automatic release checks (GitHub Actions). "none": not checked (checks are off, or the version predates them). */
export type ReleaseChecks = "none" | "queued" | "running" | "passed" | "failed" | "error";
export type RevocationReason = "malware" | "stolen" | "licence" | "broken" | "withdrawn" | "other";
export type StaffRevocation = {
  id: string; kind: "version" | "mod"; label: string; reason: RevocationReason; detail: string; ref: string; status: "requested" | "approved" | "rejected";
  emergency: boolean; needsConfirmation: boolean; at: string; decidedAt: string | null; requestedBy: string; decidedBy: string | null; confirmedBy: string | null;
};
export type GalleryState = { items: { path: string; status: "in_review" | "published"; commit: string; position: number }[] };
/** Screenshots a creator submitted, waiting for a reviewer. They are read from the creator's repository at one commit. */
export type StaffGallery = { ident: string; creator: string; source: string; repo: string; commit: string; createdAt: string; images: { id: string; path: string; size: number }[] };
export type VersionFiles = { ident: string; rev: string; size: number; sha256: string; manifest: { licence?: string; class?: string; credits?: { who: string; role: string }[]; needs?: { ident: string; range: string }[]; entry?: { file: string; kind: string }[] } | null; files: { path: string; size: number; entry: boolean; code: boolean }[]; contents: boolean };
export type TeamMember = { handle: string; role: "user" | "creator" | "staff"; level: StaffLevel; suspended: string | null; suspendedReason: string };
export type LogEntry = { id: string; at: string; actor: string; level: string; action: string; target: string; reason: string };
export type TeamRole = "creator" | "modder" | "admin" | "none";
/** `status`/`assignee`: "triaged" once a moderator took it; older servers send neither. */
export type StaffReport = { id: string; kind: string; target: string; reason: string; detail: string; createdAt: string; reporter: string | null; status?: "open" | "triaged"; assignee?: string | null };
/** Something every moderator must see at once, until one of them takes it. */
export type StaffAlert = { id: string; kind: "malware_report" | "emergency_revocation"; target: string; detail: string; ref: string; at: string };
export type StaffOverview = { applications: StaffApplication[]; versions: StaffVersion[]; reports: StaffReport[]; revocations?: StaffRevocation[]; alerts?: StaffAlert[] };
/** What the reviewer's malware scan of their copy of a version found. Publishing needs one that is clean. */
export type ReviewScan = { tool: "defender" | "virustotal"; verdict: "clean" | "detected"; detail: string };
/** The forges whose sign-in the server runs; Radicle is proven with a signed challenge instead. */
export type Forge = "github" | "gitlab" | "codeberg";
export type RepoKind = Forge | "radicle";
export type OwnershipProof = { kind: RepoKind; ref: string; as: string };
export type StaffLevel = "" | "modder" | "admin" | "owner";
export type CreatorStatus = { role: "user" | "creator" | "staff"; level: StaffLevel; /** Every repository the account proved it owns. */ repos: OwnershipProof[]; request: { status: "pending" | "approved" | "rejected"; message: string; link: string; verified: OwnershipProof | null } | null };
/** adult: 18 or older by the month the account gave. birthSet: it has been given. */
export type SecurityInfo = {
  level: "standard" | "maximum"; downgradeAt: string | null; recoveryCodesLeft: number; confirmedUntil: string | null;
  passkeys: { id: string; name: string; synced: boolean; createdAt: string; lastUsedAt: string | null }[];
  sessions: { id: string; label: string; createdAt: string; lastSeen: string; current: boolean }[];
};
export type AgeStatus = { adult: boolean; birthSet: boolean };
/** What players say about a mod. The text is plain; render it as text. */
export type ModComment = { id: string; author: string; body: string; createdAt: string; editedAt: string | null };
/** `mine` and `minutes` are null when signed out; `minutes` is the play time the server knows, `needed` what a rating takes. */
export type RatingState = { average: number | null; count: number; mine: number | null; minutes: number | null; needed: number };
export type ReportReason = "spam" | "nsfw" | "malware" | "copyright" | "abuse" | "other";

/** A program chosen by the person that starts the game for them; the game's .exe is passed to it last. Empty `exe` = none. */
/** `standalone`: the program starts the game by itself (a port with its own launcher), so the game's file is not added to its arguments. */
/** One copy of the save folder. */
export type SaveCopy = { id: string; at: number; label: string; bytes: number; files: number };
/** `dir` is empty until the person chooses the folder; then snapshots are on. `bytes` is what the folder holds now. Copies are newest first. */
export type Saves = { dir: string; keep: number; bytes: number | null; snapshots: SaveCopy[] };
export type Launcher = { exe: string; args: string; standalone: boolean };

/** A community port that lets the game run on a PC, from the short list HorizonMods offers (larp, Darner, PengVIn). `nvidia`/`amd` say which cards it supports. */
export type Port = { name: string; authors: string; url: string; nvidia: boolean; amd: boolean; notes: string; installable: boolean; local: boolean; supported: boolean };
export type MyLook = { avatar: string | null; banner: string | null; theme: string; avatarMode: "auto" | "none" | "upload"; bannerMode: "theme" | "upload" };
export type CreatorProfile = { handle: string; name: string; verified: boolean; bio: string; joined: string; role: "user" | "creator" | "moderator" | "admin" | "host"; avatar: string | null; banner: string | null; theme: string; modCount: number; installs: number; followers: number; mods: ModSummary[] };

/** An alert: a followed creator (or mod) published `ident` (`new`) or released a later version (`update`). */
export type Note = { id: string; kind: "new" | "update"; ident: string; rev: string; title: string; creator: string; createdAt: string; read: boolean };
export type Notes = { items: Note[]; unread: number };

/** A port the person follows: `seen` is the repository's newest commit when they followed it or last updated. */
export type FollowedPort = { name: string; url: string; seen: string };
/** What Install would download. `verified`: a checksum for the file is known, so the download will be checked. */
export type PortPlan = { asset: string; size: number; tag: string; verified: boolean; source: boolean };
/** `launcher` is the installed program, now the launcher. */
export type PortInstalled = { folder: string; tag: string; launcher: Launcher; note: string };
/** A port the person has installed. `sharesSaves`: its saves are the shared ones. `cacheBytes`: the shader cache HorizonMods keeps for it (null: it keeps its own). `keepsFiles`: its folder belongs to the person and is never deleted. */
export type InstalledPort = { id: string; name: string; active: boolean; sharesSaves: boolean; cacheBytes: number | null; folder: string; keepsFiles: boolean };
export type PortUpdate = { name: string; url: string; installable: boolean };
export type PortList = { gpu: { nvidia: boolean; amd: boolean; names: string[] }; items: Port[]; supportedNames: string[] };

export type Account = { kind: "guest" } | { kind: "member"; handle: string; offlineUntil: string | null };

// ---- workshop ----
export type WorkshopStatus = "uploading" | "processing" | "in_review" | "published" | "changes_requested" | "rejected";
export type WorkshopVersion = {
  rev: string; channel: ReleaseChannel; status: WorkshopStatus; note: string | null; at: string; size: number; downloads: number;
  /** The automatic release checks; absent from older builds of the app. */ checks?: ReleaseChecks;
  /** Disabled on every machine by an approved revocation. */ revoked?: boolean;
};
/** A pushed commit of the creator's local repository, to publish a pack from. */
export type PushedCommit = { sha: string; subject: string; at: string };
export type WorkshopProject = { id: string; ident: string; title: string; folder: string | null; versions: WorkshopVersion[]; adult: boolean; hidden: boolean };
/** `prefix` is where the chosen folder sits inside its repository ("" for the root, else "dir/sub/"). */
export type RepoRef = { kind: RepoKind; name: string; prefix: string };
export type ImageFile = { path: string; size: number };
export type FolderScan = { folder: string; files: string[]; draft: unknown; images: ImageFile[]; repo: RepoRef | null };
/** `repoPath` is set when the pack was also saved inside your local repository (like packs/x-1.0.0.hzpack). */
export type BuiltPack = { path: string; size: number; sha256: string; fileCount: number; repoPath: string | null };
export type PublishRequest = { projectId: string; packPath: string; channel: ReleaseChannel; changelog: string; /** The verified repository holding the pack; only needed when there are several. */ repo?: string; /** The full commit sha to publish from; absent = the latest commit. */ commit?: string };

// ---- events ----
export type Events = {
  transfers: Transfer[];
  game: GameStatus;
  launch: LaunchState;
  workshop: WorkshopProject[];
  online: boolean;
  account: Account;
  /** A horizon:// link the app was opened with. Only what the screens act on is listed. */
  deeplink: { kind: string; ident?: string };
};

export interface Backend {
  game: {
    status(): Promise<GameStatus>;
    rescan(): Promise<GameStatus>;
    selectInstall(id: string): Promise<GameStatus>;
    addFolder(path: string): Promise<GameStatus>;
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
    follow(handle: string): Promise<void>;
    unfollow(handle: string): Promise<void>;
    /** Releases from followed creators, newest first. Needs a sign-in. */
    notes(): Promise<Notes>;
    /** Marks alerts read; no ids marks all. */
    notesRead(ids?: string[]): Promise<void>;
    search(query: Partial<SearchQuery>): Promise<SearchResult>;
    detail(ident: string): Promise<ModDetail>;
    /** Screenshot sources of a mod, ready for an image tag. Empty when it has none. */
    /** `limit` is for a tile, which only needs the first picture. */
    gallery(ident: string, limit?: number): Promise<string[]>;
    rating(ident: string): Promise<RatingState>;
    /** Refused until the player has had the mod applied in a running game for `needed` minutes. */
    rate(ident: string, stars: number): Promise<{ stars: number; average: number; count: number }>;
    comments(ident: string): Promise<ModComment[]>;
    addComment(ident: string, body: string): Promise<ModComment>;
    /** Your own comment. */
    editComment(id: string, body: string): Promise<{ id: string; body: string; editedAt: string }>;
    /** Your own comment, or any of them for staff. */
    deleteComment(id: string): Promise<void>;
    report(kind: "comment" | "mod", target: string, reason: ReportReason, detail: string): Promise<void>;
    /** Queues a transfer; the mod never installs silently. */
    install(ident: string, rev?: string): Promise<Transfer>;
  };
  loadouts: {
    list(): Promise<Loadout[]>;
    create(name: string): Promise<Loadout>;
    duplicate(id: string): Promise<Loadout>;
    remove(id: string): Promise<void>;
    activate(id: string): Promise<void>;
    exportTo(id: string, path: string): Promise<void>;
    importFrom(path: string): Promise<Loadout>;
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
    resetToStock(): Promise<void>;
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
    applyMod(ident: string): Promise<Transfer>;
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
    /** The account's security as the server has it. Passkeys are managed on the website only. */
    security(): Promise<SecurityInfo>;
    /** Ends one of the other sign-ins of this account. */
    endSession(id: string): Promise<void>;
    /** A one-time code for the website's confirm page: the passkey is checked there and this app's sign-in then counts as confirmed for 5 minutes. */
    confirmCode(): Promise<string>;
    /** The one line on the public profile (up to 160 characters); returns what was saved. */
    setBio(bio: string): Promise<string>;
    /** How the profile looks to others, with the source each image uses. */
    look(): Promise<MyLook>;
    /** Sends an own picture or banner (base64 of a PNG, JPEG or WebP the UI already shrank). Creators and staff only. */
    setImage(kind: "avatar" | "banner", data: string): Promise<MyLook>;
    removeImage(kind: "avatar" | "banner"): Promise<MyLook>;
    /** Picture source (auto: Fluxer picture, none: letter, upload), banner source (theme, upload) and banner theme (t1 to t12, "" for the default). Own images are sent from the website. */
    setLook(change: { avatar?: "auto" | "none" | "upload"; banner?: "theme" | "upload"; theme?: string }): Promise<MyLook>;
    /** Whether this account has given a date of birth, and whether it makes them 18 or older. Guests are not asked. */
    age(): Promise<AgeStatus>;
    /** Given once, right after signing in. Only the month and year are kept. */
    setBirth(year: number, month: number): Promise<AgeStatus>;
  };
  workshop: {
    projects(): Promise<WorkshopProject[]>;
    createProject(title: string, ident: string, adult?: boolean): Promise<WorkshopProject>;
    /** Marks one of your mods 18+. Only staff can take the mark off. */
    markAdult(ident: string): Promise<void>;
    /** Takes one of your mods off the site. The team can bring it back; copies people already installed keep working. */
    deleteProject(ident: string): Promise<void>;
    /** Withdraws one of your versions (published or in review): it stops downloading at once, and players see the reason. */
    withdrawVersion(ident: string, rev: string, reason: string): Promise<void>;
    /** Hides your mod from the site, search and downloads, or shows it again. Copies people installed are not affected. */
    setHidden(ident: string, hidden: boolean): Promise<void>;
    /** The screenshots of one of your mods as the server has them. */
    gallery(ident: string): Promise<GalleryState>;
    /** Sends up to five PNG or JPEG paths of your verified repository for review. The server reads the files itself. */
    /** `repo`: which verified repository the images come from; only needed when there are several. */
    setGallery(ident: string, paths: string[], repo?: string): Promise<void>;
    scanFolder(folder: string): Promise<FolderScan>;
    /** One PNG or JPEG of the chosen folder (up to 2 MiB) for the screenshot picker and the live preview. */
    image(folder: string, path: string): Promise<{ mime: string; data: string }>;
    /** Subjects of the latest commits of the folder's repository (newest first), for writing a changelog. */
    recentCommits(folder: string): Promise<string[]>;
    /** Pushed commits of the folder's repository, newest first. */
    pushedCommits(folder: string): Promise<PushedCommit[]>;
    /** The long description on the mod's page. */
    setDescription(ident: string, text: string): Promise<void>;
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
    /** A port the person already has, as an unpacked folder or the .zip it came in (larp). A folder is started in place; a .zip is unpacked into the app's ports folder. */
    useFolder(name: string, path: string): Promise<PortInstalled>;
    /** Looks for a copy of a port that can be installed here which the person installed themselves; its program's path, or null. */
    detect(url: string): Promise<string | null>;
    /** Uses that copy in place, with its own settings, shaders and saves. `path` is its program or folder. */
    useExisting(name: string, url: string, path: string): Promise<PortInstalled>;
    /** The ports installed here, and which one starts the game. */
    installed(): Promise<InstalledPort[]>;
    /** Makes another installed port the one that starts the game. Its saves are the same as the others', so the story carries over. Needs the game closed. */
    activate(id: string): Promise<Launcher>;
    /** Takes a port off. Saves always stay. `removeShaders` also deletes the shader cache kept for it; otherwise it waits for a reinstall. */
    uninstall(id: string, removeShaders: boolean): Promise<InstalledPort[]>;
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
    fileHash(path: string): Promise<{ sha256: string; size: number }>;
    /** Scans one file with Windows Defender on this PC. Nothing is uploaded or removed. */
    defenderScan(path: string): Promise<{ clean: boolean; detail: string }>;
    isOnline(): Promise<boolean>;
    /** True once after a setup in which the person asked to choose a mod loader. */
    loaderWanted(): Promise<boolean>;
    /** The horizon:// link that started the app, once; null when it was started normally or the link was already taken. */
    pendingLink(): Promise<{ kind: string; ident?: string } | null>;
    /** Opens a web address in the default browser. */
    openUrl(url: string): Promise<void>;
    /** Messages the launcher left that were not shown yet, oldest first. */
    notices(): Promise<LocalNotice[]>;
    /** Marks messages as shown, so they are not returned again. */
    noticesRead(ids: number[]): Promise<void>;
  };
  /** Review of creator applications and versions. The server answers 403 unless the account is staff. */
  staff: {
    overview(): Promise<StaffOverview>;
    galleries(): Promise<StaffGallery[]>;
    /** One waiting screenshot as an image address. */
    galleryImage(id: string): Promise<string>;
    decideGallery(ident: string, action: "approve" | "reject" | "remove", message: string): Promise<void>;
    versionFiles(id: string): Promise<VersionFiles>;
    /** A ZIP copy of a version's pack for the reviewer, checked against the server's size and SHA-256. Never installed. */
    downloadVersion(id: string): Promise<{ path: string; sha256: string; size: number }>;
    /** Shows a copy taken with downloadVersion in the file manager. */
    revealCopy(path: string): Promise<void>;
    team(): Promise<TeamMember[]>;
    setRole(handle: string, role: TeamRole, reason: string): Promise<TeamMember[]>;
    suspend(handle: string, reason: string, lift: boolean): Promise<void>;
    markAdult(ident: string, adult: boolean, reason: string): Promise<void>;
    fixBirth(handle: string, year: number, month: number, reason: string): Promise<void>;
    log(actor: string, action: string, before: string): Promise<LogEntry[]>;
    decide(kind: "application" | "version" | "report", id: string, approve: boolean, message: string, scan?: ReviewScan): Promise<StaffOverview>;
    /** Takes an open report, or hands back one you took. */
    assignReport(id: string, take: boolean): Promise<StaffOverview>;
    /** Admin: pulls a published version of anyone's mod. */
    yankVersion(ident: string, rev: string, reason: string): Promise<void>;
    /** Brings back a mod its creator deleted. */
    restoreMod(ident: string, reason: string): Promise<void>;
    /** Runs a version's automatic release checks again. */
    recheck(id: string): Promise<StaffOverview>;
    /** Sends a version in review back to its creator with what to change. */
    requestChanges(id: string, message: string): Promise<StaffOverview>;
    /** Takes a staff alert: it leaves every moderator's list. */
    alertSeen(id: string): Promise<StaffOverview>;
    /** Approve or reject a revocation request, or confirm an emergency revocation. */
    decideRevocation(id: string, action: "approve" | "reject" | "confirm", message: string): Promise<StaffOverview>;
    /** Asks to revoke a version (`rev`) or a whole mod; `emergency` (admins, malware with evidence in `detail`) takes effect at once. */
    revoke(r: { ident: string; rev?: string; reason: RevocationReason; detail: string; emergency: boolean }): Promise<StaffOverview>;
  };
  on<E extends keyof Events>(event: E, handler: (payload: Events[E]) => void): Unsubscribe;
}
