// In-memory Backend with the demo data from the mockups. Used by `vite dev`, tests and any non-Tauri run.
import { checkPack, type Discover, type ModDetail, type ModSummary, type SearchQuery, type SearchResult } from "@horizon/contracts";
import { autoSort, computeClashes } from "../lib/sequence";
import type {
  Note, MyLook, LocalNotice,
  StaffGallery, ModComment,
  Account, AgeStatus, ApplyPreview, Backend, BuiltPack, CreatorStatus, OwnershipProof, Events, StaffLevel, LogEntry, StaffOverview, TeamMember, FolderScan, GameStatus, LaunchMode, LaunchState, LibraryMod, Loadout,
  IndexStatus, PublishRequest, SequenceState, Settings, Transfer, UpdatePolicy, UpdateReport, Unsubscribe, WorkshopProject, WorkshopStatus,
} from "./contract";

const SHA = "a".repeat(64);
const BUILD = "1.0.2.1";

type Seed = [ident: string, title: string, owner: string, topic: string, rev: string, on: boolean, files: string[], extra?: Partial<LibraryMod>];
const SEEDS: Seed[] = [
  ["nova-ridge/gulf-coast-dusk", "Gulf Coast Dusk", "Nova Ridge", "Visual", "2.1.0", true, ["horizon/visual/sky.cfg"], { verifiedCreator: true }],
  ["marlow/low-tide-traffic", "Low Tide Traffic", "Marlow", "Gameplay", "1.4.2", true, ["horizon/traffic/vehicles.meta", "horizon/traffic/density.cfg"], { needs: ["horizon/pulse-runtime"], class: "plugin", verifiedCreator: true }],
  ["rook-garage/salt-and-chrome", "Salt & Chrome Pack", "Rook Garage", "Vehicles", "3.0.1", true, ["horizon/traffic/vehicles.meta", "horizon/vehicles/chrome.pak"], { otherRevs: ["2.9.0"] }],
  ["tern/everglade-ambience", "Everglade Ambience", "Tern", "Audio", "0.9.0", true, ["horizon/audio/everglade.bank"]],
  ["kestrel/neon-pavement", "Neon Pavement", "Kestrel", "Visual", "1.2.0", true, ["horizon/visual/pavement.tex"], { compat: "needs-update" }],
  ["marlow/quiet-streets", "Quiet Streets", "Marlow", "Gameplay", "1.0.3", false, ["horizon/traffic/density.cfg"], { clashes: ["rook-garage/cruise-control-plus"] }],
  ["tern/dockside-radio", "Dockside Radio", "Tern", "Audio", "0.4.0", false, ["horizon/audio/dockside.bank"], { scan: "pending" }],
  ["lumen/harbor-lights", "Harbor Lights", "Lumen", "Visual", "2.0.0", true, ["horizon/visual/lights.cfg"], { loadAfter: ["nova-ridge/gulf-coast-dusk"] }],
  ["rook-garage/cruise-control-plus", "Cruise Control+", "Rook Garage", "Gameplay", "0.7.1", true, ["horizon/scripts/cruise.dll"], { class: "plugin", needs: ["horizon/pulse-runtime"], pinnedRev: "0.7.1" }],
  ["horizon/pulse-runtime", "Pulse runtime", "HorizonMods", "Hooks", "1.0.0", true, ["horizon/pulse/runtime.dll"], { class: "hook", verifiedCreator: true }],
];

const mkMod = ([ident, title, owner, topic, rev, enabled, files, extra]: Seed): LibraryMod => ({
  ident, title, owner, topic, rev, enabled, files, otherRevs: [], pinnedRev: null, compat: "compatible", scan: "clean", verifiedCreator: false,
  class: "asset", blurb: `By ${owner}. ${title} for GTA VI.`, needs: [], clashes: [], loadAfter: [], hostNote: null, startsGame: false, damaged: false,
  tunables: [{ key: "intensity", label: "Intensity", kind: "number", value: 5 }, { key: "ambient", label: "Ambient layer", kind: "toggle", value: true }],
  ...extra,
});

const CATALOG: ModSummary[] = [
  ["nova-ridge/gulf-coast-dusk", "Gulf Coast Dusk", "nova_ridge", "asset", ["visual"], 18400, 4.8],
  ["marlow/low-tide-traffic", "Low Tide Traffic", "marlow", "plugin", ["gameplay"], 12100, 4.6],
  ["rook-garage/salt-and-chrome", "Salt & Chrome Pack", "rook_garage", "asset", ["vehicles"], 9800, 4.9],
  ["tern/everglade-ambience", "Everglade Ambience", "tern", "asset", ["audio"], 4300, 4.4],
  ["kestrel/neon-pavement", "Neon Pavement", "kestrel", "asset", ["visual"], 7600, 4.2],
  ["lumen/harbor-lights", "Harbor Lights", "lumen", "asset", ["visual"], 6900, 4.7],
  ["rook-garage/cruise-control-plus", "Cruise Control+", "rook_garage", "plugin", ["gameplay"], 3100, null],
  ["pier9/after-hours-pack", "After Hours Pack", "pier9", "asset", ["visual", "nsfw"], 2200, 4.0, true],
  ["delta/wave-riders", "Wave Riders", "delta_co", "bundle", ["vehicles"], 1500, 4.5],
].map(([ident, title, owner, cls, topics, installs, rating, nsfw], i) => ({
  ident: ident as string, title: title as string, blurb: `By ${owner as string}. ${title as string} for GTA VI.`, class: cls as ModSummary["class"],
  topics: topics as string[], owner: owner as string, latestRev: "1.0." + i, builds: [BUILD], installs: installs as number,
  rating: rating as number | null, nsfw: Boolean(nsfw), cover: null,
}));

const DAY = "2026-12-01T10:00:00Z";
const tick = <T>(v: T) => Promise.resolve(v);
const SAMPLE_SHOT = `data:image/svg+xml;utf8,${encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="640" height="360"><defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#2a1d4d"/><stop offset="1" stop-color="#0c0818"/></linearGradient></defs><rect width="640" height="360" fill="url(#g)"/><path d="M0 250 Q160 210 320 250 T640 240 V360 H0Z" fill="#1b1233"/></svg>')}`;
CATALOG[1]!.cover = SAMPLE_SHOT; // one tile shows a real picture, the rest keep the generated art

export type MockOptions = { onboarded?: boolean; online?: boolean; simulate?: boolean; role?: CreatorStatus["role"]; level?: StaffLevel };

export class MockBackend implements Backend {
  private handlers: { [E in keyof Events]: Set<(p: Events[E]) => void> } = { transfers: new Set(), game: new Set(), launch: new Set(), workshop: new Set(), online: new Set(), account: new Set(), deeplink: new Set() };
  private galleryPaths: string[] = [];
  /** Minutes this player has with each mod, ratings and comments, for the mock catalog. */
  private savesDir = "";
  private savesKeep = 5;
  private copies: { id: string; at: number; label: string; bytes: number; files: number }[] = [];
  private launcherSet: { exe: string; args: string; standalone: boolean } = { exe: "", args: "", standalone: false };
  private played = new Map<string, number>([["rook-garage/salt-and-chrome", 20]]);
  private stars = new Map<string, number>();
  private notes: Note[] = [
    { id: "n1", kind: "new", ident: "kestrel/pulse-hook-kit", rev: "1.0.0", title: "Pulse Hook Kit", creator: "kestrel", createdAt: new Date(Date.now() - 2 * 3_600_000).toISOString(), read: false },
    { id: "n2", kind: "update", ident: "sable/night-traffic", rev: "1.3.0", title: "Night Traffic", creator: "sable", createdAt: new Date(Date.now() - 26 * 3_600_000).toISOString(), read: true },
  ];
  private talk = new Map<string, ModComment[]>();
  private waitingGalleries: StaffGallery[] = [];
  private descriptions = new Map<string, string>();
  private mods = SEEDS.map(mkMod);
  private order = this.mods.map((m) => m.ident);
  private locked: string[] = [];
  private lo: (Loadout & { on: Set<string> })[] = [];
  private tr: Transfer[] = [];
  private launchState: LaunchState = { phase: "idle", mode: null, message: "", suspect: null };
  private online: boolean;
  private seq = 0;
  /** Files written to disk by exportTo; lets tests assert the call. */
  readonly exported: { id: string; path: string }[] = [];
  private gs: GameStatus = {
    installs: [{ id: "steam-1", store: "steam", path: "C:/Games/Steam/steamapps/common/GTA VI", build: BUILD, icon: null, consoleBuild: false }, { id: "epic-1", store: "epic", path: "D:/Epic/GTAVI", build: "1.0.1.0", icon: null, consoleBuild: false }],
    activeId: "steam-1", atlas: "verified", atlasIssuedAt: DAY, running: false, drift: false, hooks: ["pulse"],
  };
  private cfg: Settings;
  private acct: Account = { kind: "guest" };
  foundCopies: Record<string, string> = {};
  private born: AgeStatus = { adult: false, birthSet: false };
  /** Security of the mock account; tests switch it to "maximum" to see the confirm flow. */
  secLevel: "standard" | "maximum" = "standard";
  private confirmed = false;
  private sessions = [
    { id: "s1", label: "HorizonMods (Tauri)", createdAt: "2026-12-15T09:00:00Z", lastSeen: "2026-12-17T20:00:00Z", current: true },
    { id: "s2", label: "Mozilla/5.0 Chrome/131", createdAt: "2026-12-10T18:00:00Z", lastSeen: "2026-12-16T12:00:00Z", current: false },
  ];
  private projects: WorkshopProject[] = [{ id: "p1", ident: "marlow/low-tide-traffic", title: "Low Tide Traffic", folder: null, adult: false, hidden: false, versions: [
    { rev: "1.5.0-beta.1", channel: "beta", status: "in_review", note: null, at: DAY, size: 51_200_000, downloads: 0, checks: "running" },
    { rev: "1.4.2", channel: "release", status: "published", note: null, at: "2026-12-10T10:00:00Z", size: 48_000_000, downloads: 1284 },
    { rev: "1.4.1", channel: "release", status: "published", note: null, at: "2026-11-28T10:00:00Z", size: 47_400_000, downloads: 903 }] }];
  private policies = new Map<string, UpdatePolicy>();

  private creator: CreatorStatus = { role: "creator", level: "", repos: [], request: null };
  private addRepo(p: OwnershipProof) {
    this.creator.repos = [...this.creator.repos.filter((r) => r.ref.toLowerCase() !== p.ref.toLowerCase()), p];
    if (this.creator.request) this.creator.request.verified = p;
  }

  constructor(opts: MockOptions = {}) {
    this.creator.role = opts.role ?? "creator";
    this.creator.level = opts.role === "staff" ? opts.level ?? "admin" : "";
    this.online = opts.online ?? true;
    this.cfg = { dataDir: "C:/Users/you/AppData/Roaming/HorizonMods", deploy: "hardlink", channel: "stable", telemetry: false, crashReports: true, nsfw: false, streamerMode: false, updatePolicy: "notify", onboarded: opts.onboarded ?? true };
    this.lo = [this.mkLoadout("Daily Drive", true), this.mkLoadout("Clean Screens", false, ["nova-ridge/gulf-coast-dusk"]), this.mkLoadout("Audio Only", false, ["tern/everglade-ambience"])];
    if (opts.simulate) setInterval(() => this.step(), 700);
  }

  private mkLoadout(name: string, active: boolean, only?: string[]) {
    const on = new Set(only ?? this.mods.filter((m) => m.enabled).map((m) => m.ident));
    return { id: `l${++this.seq}`, name, active, on, enabledCount: on.size, updatedAt: DAY };
  }
  private emit<E extends keyof Events>(e: E, p: Events[E]) { this.handlers[e].forEach((h) => h(p)); }
  on<E extends keyof Events>(event: E, handler: (p: Events[E]) => void): Unsubscribe {
    this.handlers[event].add(handler);
    return () => void this.handlers[event].delete(handler);
  }
  /** Advances transfers and workshop reviews one step; driven by a timer in dev and called directly in tests. */
  step() {
    for (const t of this.tr) {
      if (t.state === "queued") t.state = "active";
      else if (t.state === "active") {
        t.bytesDone = Math.min(t.bytesTotal, t.bytesDone + Math.ceil(t.bytesTotal / 4));
        t.bytesPerSec = 2_400_000;
        if (t.bytesDone >= t.bytesTotal) { t.state = "done"; t.bytesPerSec = 0; this.completeInstall(t); }
      }
    }
    const next: Record<string, WorkshopStatus> = { uploading: "processing", processing: "in_review", in_review: "published" };
    for (const p of this.projects) for (const v of p.versions) v.status = next[v.status] ?? v.status;
    this.emit("transfers", this.tr.map((t) => ({ ...t })));
    this.emit("workshop", structuredClone(this.projects));
  }
  private completeInstall(t: Transfer) {
    if (this.mods.some((m) => m.ident === t.ident)) return;
    const s = CATALOG.find((c) => c.ident === t.ident);
    if (!s) return;
    this.mods.push(mkMod([s.ident, s.title, s.owner, s.topics[0] ?? "Misc", t.rev, false, [`horizon/${s.ident.split("/")[1]}.dat`], { class: s.class }]));
    this.order.push(s.ident);
  }
  private requireOnline() { if (!this.online) throw new Error("You are offline. Showing what is cached."); }
  private sequenceState(): SequenceState { return { order: [...this.order], locked: [...this.locked], clashes: computeClashes(this.order, this.mods) }; }
  private find(ident: string) {
    const m = this.mods.find((x) => x.ident === ident);
    if (!m) throw new Error(`Not installed: ${ident}`);
    return m;
  }
  setOnline(v: boolean) { this.online = v; this.emit("online", v); }

  readonly game: Backend["game"] = {
    status: () => tick(structuredClone(this.gs)),
    rescan: () => tick(structuredClone(this.gs)),
    // The mock accepts any folder and shows the app logo as the game icon.
    hero: () => tick(null),
    addFolder: (path: string) => { const id = "manual-" + this.gs.installs.length; this.gs.installs.push({ id, store: "manual", path, build: BUILD, icon: "/logo.png", consoleBuild: false }); this.gs.activeId = id; this.emit("game", structuredClone(this.gs)); return tick(structuredClone(this.gs)); },
    selectInstall: (id: string) => { this.gs.activeId = id; this.emit("game", structuredClone(this.gs)); return tick(structuredClone(this.gs)); },
  };

  readonly library: Backend["library"] = {
    list: () => tick(structuredClone(this.mods)),
    demoSeed: () => tick(0),
    installFromFile: async (path) => {
      const name = path.split(/[\\/]/).pop()?.replace(/\.hzpack$/, "") ?? "pack";
      if (!path.endsWith(".hzpack")) throw new Error("Only .hzpack files install directly. Use the import wizard for .zip archives.");
      const m = mkMod([`local/${name}`, name, "You", "Misc", "1.0.0", false, [`horizon/${name}.dat`]]);
      this.mods.push(m); this.order.push(m.ident);
      return structuredClone(m);
    },
    repair: async (ident) => { this.find(ident); return { id: "repair-" + ident, ident, rev: "1.0.0", state: "queued", bytesDone: 0, bytesTotal: 1, bytesPerSec: 0, error: null }; },
    uninstall: async (ident) => { this.find(ident); this.mods = this.mods.filter((m) => m.ident !== ident); this.order = this.order.filter((i) => i !== ident); },
    setEnabled: async (ident, enabled) => {
      const m = this.find(ident);
      if (this.gs.running) throw new Error("Close the game before changing mods.");
      m.enabled = enabled;
    },
    pinVersion: async (ident, rev) => { this.find(ident).pinnedRev = rev; },
    setTunable: async (ident, key, value) => {
      const t = this.find(ident).tunables.find((x) => x.key === key);
      if (!t) throw new Error(`Unknown option ${key}`);
      t.value = value;
    },
  };

  readonly catalog: Backend["catalog"] = {
    discover: async () => {
      this.requireOnline();
      const shown = CATALOG.filter((m) => !m.nsfw || this.mayShowAdult());
      const d: Discover = { sections: [{ id: "featured", title: "Featured", items: shown.slice(0, 3) }, { id: "trending", title: "Trending", items: shown.slice(2, 6) }, { id: "new", title: "New this week", items: shown.slice(-3) }] };
      return d;
    },
    search: async (q: Partial<SearchQuery>) => {
      this.requireOnline();
      const needle = (q.q ?? "").trim().toLowerCase();
      const base = CATALOG.filter((m) => (!m.nsfw || this.mayShowAdult()) && (!q.build || m.builds.includes(q.build)) && (!needle || `${m.title} ${m.owner} ${m.topics.join(" ")}`.toLowerCase().includes(needle)));
      const count = (vals: string[]) => [...new Set(vals)].map((value) => ({ value, count: vals.filter((v) => v === value).length }));
      let items = base.filter((m) => (!q.class || m.class === q.class) && (!q.topic || m.topics.includes(q.topic)));
      const sorters: Record<string, (a: ModSummary, b: ModSummary) => number> = {
        trending: (a, b) => b.installs - a.installs, new: (a, b) => b.latestRev.localeCompare(a.latestRev),
        updated: (a, b) => a.title.localeCompare(b.title), rating: (a, b) => (b.rating ?? 0) - (a.rating ?? 0),
      };
      items = [...items].sort(sorters[q.sort ?? "trending"]);
      const r: SearchResult = { items, total: items.length, facets: { class: count(base.map((m) => m.class)), topic: count(base.flatMap((m) => m.topics)) } };
      return r;
    },
    gallery: async () => [SAMPLE_SHOT, SAMPLE_SHOT],
    rating: async (ident) => {
      const s = CATALOG.find((m) => m.ident === ident);
      const signed = this.acct.kind === "member";
      return { average: s?.rating ?? null, count: s?.rating ? 12 : 0, mine: signed ? this.stars.get(ident) ?? null : null, minutes: signed ? this.played.get(ident) ?? 0 : null, needed: 15 };
    },
    creator: async (handle) => {
      const mods = CATALOG.filter((m) => m.owner === handle);
      if (mods.length === 0) throw new Error("no such creator");
      return { handle, name: handle, verified: true, bio: "", joined: "2026-09-01", role: "creator" as const, avatar: null, banner: null, theme: "", modCount: mods.length, installs: mods.reduce((n, m) => n + m.installs, 0), followers: 240, mods };
    },
    following: async () => ({ creators: [...this.creatorsFollowed], mods: [] }),
    follow: async (handle) => { if (!this.creatorsFollowed.includes(handle)) this.creatorsFollowed = [...this.creatorsFollowed, handle]; },
    unfollow: async (handle) => { this.creatorsFollowed = this.creatorsFollowed.filter((h) => h !== handle); },
    notes: async () => {
      if (this.acct.kind !== "member") throw new Error("Sign in to do this.");
      return { items: this.notes.map((n) => ({ ...n })), unread: this.notes.filter((n) => !n.read).length };
    },
    notesRead: async (ids) => { this.notes.forEach((n) => { if (!ids?.length || ids.includes(n.id)) n.read = true; }); },
    rate: async (ident, stars) => {
      if (this.acct.kind !== "member") throw new Error("Sign in to do this.");
      if ((this.played.get(ident) ?? 0) < 15) throw new Error("play with this mod for 15 minutes before rating it");
      this.stars.set(ident, stars);
      return { stars, average: stars, count: 13 };
    },
    comments: async (ident) => this.talk.get(ident) ?? [],
    addComment: async (ident, body) => {
      if (this.acct.kind !== "member") throw new Error("Sign in to do this.");
      const c: ModComment = { id: `c${Math.random().toString(16).slice(2)}`, author: this.acct.handle, body: body.trim(), createdAt: new Date().toISOString(), editedAt: null };
      this.talk.set(ident, [c, ...(this.talk.get(ident) ?? [])]);
      return c;
    },
    editComment: async (id, body) => {
      const editedAt = new Date().toISOString();
      for (const [k, v] of this.talk) this.talk.set(k, v.map((c) => (c.id === id ? { ...c, body: body.trim(), editedAt } : c)));
      return { id, body: body.trim(), editedAt };
    },
    deleteComment: async (id) => { for (const [k, v] of this.talk) this.talk.set(k, v.filter((c) => c.id !== id)); },
    report: async () => undefined,
    detail: async (ident) => {
      this.requireOnline();
      const s = CATALOG.find((m) => m.ident === ident);
      if (!s) throw new Error(`Unknown mod ${ident}`);
      const d: ModDetail = {
        ...s, description: `${s.title} is a community mod for GTA VI.\n\nIt works with build ${BUILD}.`,
        needs: s.class === "plugin" ? [{ ident: "horizon/pulse-runtime", range: "^1.0.0" }] : [],
        versions: [{ rev: s.latestRev, channel: "release", changelog: "Smoother result near the coast road.", builds: [BUILD], size: 48_000_000, sha256: SHA, publishedAt: DAY, status: "published" }],
      };
      return d;
    },
    install: async (ident, rev) => {
      this.requireOnline();
      const s = CATALOG.find((m) => m.ident === ident);
      if (!s) throw new Error(`Unknown mod ${ident}`);
      const t: Transfer = { id: `t${++this.seq}`, ident, rev: rev ?? s.latestRev, state: "queued", bytesDone: 0, bytesTotal: 48_000_000, bytesPerSec: 0, error: null };
      this.tr.push(t);
      this.emit("transfers", this.tr.map((x) => ({ ...x })));
      return { ...t };
    },
  };

  readonly loadouts: Backend["loadouts"] = {
    list: () => tick(this.lo.map(({ on: _on, ...l }) => ({ ...l, enabledCount: l.active ? this.mods.filter((m) => m.enabled).length : l.enabledCount }))),
    create: async (name) => {
      if (!name.trim()) throw new Error("Give the loadout a name.");
      const l = { ...this.mkLoadout(name.trim(), false, []), };
      this.lo.push(l);
      const { on: _on, ...pub } = l;
      return pub;
    },
    duplicate: async (id) => {
      const src = this.lo.find((l) => l.id === id);
      if (!src) throw new Error("No such loadout");
      const l = { ...this.mkLoadout(`${src.name} copy`, false, [...src.on]) };
      this.lo.push(l);
      const { on: _on, ...pub } = l;
      return pub;
    },
    remove: async (id) => {
      const l = this.lo.find((x) => x.id === id);
      if (l?.active) throw new Error("Switch to another loadout before deleting the active one.");
      this.lo = this.lo.filter((x) => x.id !== id);
    },
    activate: async (id) => {
      const l = this.lo.find((x) => x.id === id);
      if (!l) throw new Error("No such loadout");
      const prev = this.lo.find((x) => x.active);
      if (prev) { prev.on = new Set(this.mods.filter((m) => m.enabled).map((m) => m.ident)); prev.enabledCount = prev.on.size; }
      this.lo.forEach((x) => (x.active = x.id === id));
      this.mods.forEach((m) => (m.enabled = l.on.has(m.ident)));
    },
    exportTo: async (id, path) => { this.exported.push({ id, path }); },
    importFrom: async (path) => {
      if (!path.endsWith(".hzloadout")) throw new Error("That is not a loadout file.");
      const l = this.mkLoadout("Imported loadout", false, []);
      this.lo.push(l);
      const { on: _on, ...pub } = l;
      return pub;
    },
  };

  readonly sequence: Backend["sequence"] = {
    get: () => tick(this.sequenceState()),
    set: async (order, locked) => { this.order = [...order]; this.locked = [...locked]; return this.sequenceState(); },
    autoSort: async () => { this.order = autoSort(this.order, this.locked, this.mods).order; return this.sequenceState(); },
  };

  readonly apply: Backend["apply"] = {
    preview: async (mode: LaunchMode): Promise<ApplyPreview> => {
      const on = mode === "modded" ? this.mods.filter((m) => m.enabled) : [];
      return {
        mode, filesToWrite: on.reduce((n, m) => n + m.files.length, 0), filesToRestore: this.mods.filter((m) => m.enabled).reduce((n, m) => n + m.files.length, 0),
        overwrites: mode === "modded" ? computeClashes(this.order, this.mods).filter((c) => c.kind === "file").flatMap((c) => c.files.map((path) => ({ path, from: c.idents[0] as string, to: c.idents[1] as string }))) : [],
        warnings: mode === "modded" && this.gs.drift ? ["Game files changed since the last apply."] : [],
      };
    },
    launch: async (mode) => {
      const set = (s: LaunchState) => { this.launchState = s; this.emit("launch", s); };
      set({ phase: "applying", mode, message: mode === "stock" ? "Restoring original files" : "Applying mods", suspect: null });
      set({ phase: "verifying", mode, message: "Verifying files", suspect: null });
      set({ phase: "starting", mode, message: "Starting GTA VI", suspect: null });
      this.gs.running = true;
      set({ phase: "running", mode, message: "Game is running", suspect: null });
    },
    resetToStock: async () => { this.mods.forEach((m) => (m.enabled = false)); this.gs.running = false; this.gs.drift = false; this.launchState = { phase: "idle", mode: null, message: "Reset to stock complete", suspect: null }; this.emit("launch", this.launchState); },
    launchState: () => tick({ ...this.launchState }),
  };

  readonly transfers: Backend["transfers"] = {
    list: () => tick(this.tr.map((t) => ({ ...t }))),
    pause: async (id) => this.setTransfer(id, (t) => { if (t.state === "active" || t.state === "queued") t.state = "paused"; }),
    resume: async (id) => this.setTransfer(id, (t) => { if (t.state === "paused") t.state = "queued"; }),
    cancel: async (id) => this.setTransfer(id, (t) => { if (t.state !== "done") t.state = "cancelled"; }),
  };
  private setTransfer(id: string, f: (t: Transfer) => void) {
    const t = this.tr.find((x) => x.id === id);
    if (!t) throw new Error("No such transfer");
    f(t);
    this.emit("transfers", this.tr.map((x) => ({ ...x })));
  }

  /** Tests set this to see the expired-index banner. */
  indexState: IndexStatus["state"] = "fresh";
  readonly updates: Backend["updates"] = {
    indexStatus: async () => ({ enabled: true, state: this.indexState, seq: 12, fetchedAt: DAY }),
    refreshIndex: async () => ({ enabled: true, state: this.indexState, seq: 12, fetchedAt: DAY }),
    check: async (): Promise<UpdateReport> => ({
      checkedAt: DAY,
      mods: [
        { ident: "kestrel/neon-pavement", from: "1.2.0", to: "1.3.0", policy: this.policies.get("kestrel/neon-pavement") ?? "notify", compatible: true },
        { ident: "tern/everglade-ambience", from: "0.9.0", to: "1.0.0", policy: this.policies.get("tern/everglade-ambience") ?? "notify", compatible: false },
      ],
      app: { current: "0.1.0", available: "0.2.0", forced: false },
    }),
    applyMod: async (ident) => this.catalog.install(ident),
    applyApp: async () => undefined,
    setPolicy: async (ident, policy) => { this.policies.set(ident, policy); },
  };

  /** The server shows adult mods only to a signed-in adult who asked for them. */
  private mayShowAdult = () => this.cfg.nsfw && this.acct.kind === "member" && this.born.adult;

  readonly settings: Backend["settings"] = {
    get: () => tick({ ...this.cfg }),
    update: async (patch) => { this.cfg = { ...this.cfg, ...patch }; return { ...this.cfg }; },
  };
  private mine: MyLook = { avatar: null, banner: null, theme: "", avatarMode: "auto", bannerMode: "theme" };
  private creatorsFollowed = ["sable", "quill"];
  private follows: { name: string; url: string; seen: string }[] = [];
  private installedPorts: { id: string; name: string; exe: string; sharesSaves: boolean; cacheBytes: number | null; keepsFiles: boolean }[] = [
    { id: "larp", name: "larp", exe: "C:\\Windows\\powershell.exe", sharesSaves: true, cacheBytes: 2_400_000_000, keepsFiles: true },
    { id: "kelvaroq", name: "Kelvaroq", exe: "C:\\ports\\kelvaroq\\Kelvaroq.exe", sharesSaves: false, cacheBytes: null, keepsFiles: false },
  ];
  private portsView() {
    return this.installedPorts.map((p) => ({ id: p.id, name: p.name, active: this.launcherSet.exe === p.exe, sharesSaves: p.sharesSaves, cacheBytes: p.cacheBytes, folder: "", keepsFiles: p.keepsFiles }));
  }
  readonly ports: Backend["ports"] = {
    installed: async () => this.portsView(),
    activate: async (id) => {
      const p = this.installedPorts.find((x) => x.id === id);
      if (!p) throw new Error("That port is not installed.");
      this.launcherSet = { exe: p.exe, args: "", standalone: true };
      return { ...this.launcherSet };
    },
    uninstall: async (id) => {
      const p = this.installedPorts.find((x) => x.id === id);
      this.installedPorts = this.installedPorts.filter((x) => x.id !== id);
      if (p && this.launcherSet.exe === p.exe) this.launcherSet = { exe: "", args: "", standalone: false };
      return this.portsView();
    },
    followed: async () => [...this.follows],
    follow: async (name, url) => {
      if (!/^https:\/\/(github\.com|codeberg\.org|git\.gtahub\.st)\//.test(url)) throw new Error("HorizonMods cannot check this host for updates. Open the repository yourself now and then.");
      this.follows = [...this.follows.filter((f) => f.url !== url), { name, url, seen: "aaa" }];
      return [...this.follows];
    },
    unfollow: async (url) => { this.follows = this.follows.filter((f) => f.url !== url); return [...this.follows]; },
    markUpdated: async () => [...this.follows],
    plan: async (url) => {
      if (url.includes("radicle.network")) return { asset: "PengVIn (built from its signed source)", size: 0, tag: "signed release", verified: true, source: true };
      if (!url.includes("port-")) throw new Error("The latest releases of this port have no ready-to-run .exe for Windows and your graphics card. Open the repository and install it yourself.");
      return { asset: "port-launcher.exe", size: 48_000_000, tag: "v1", verified: !url.includes("port-c"), source: false };
    },
    install: async (name, url, allowUnverified) => {
      if (url.includes("port-c") && !allowUnverified) throw new Error("This release has no checksum, so the download cannot be checked. Confirm that you want to install it anyway.");
      this.follows = [...this.follows.filter((f) => f.url !== url), { name, url, seen: "aaa" }];
      const folder = "C:\\Users\\you\\AppData\\Roaming\\app.horizonmods.launcher\\ports\\someone__" + url.split("/").pop() + "\\v1";
      this.launcherSet = { exe: folder + "\\port-launcher.exe", args: "", standalone: true };
      this.installedPorts = [...this.installedPorts.filter((p) => p.id !== name), { id: name, name, exe: this.launcherSet.exe, sharesSaves: false, cacheBytes: null, keepsFiles: false }];
      return { folder, tag: "v1", launcher: { ...this.launcherSet }, note: "" };
    },
    /** Tests set this to pretend a copy of the port exists on the PC. */
    detect: async (url) => (this.foundCopies[url] ?? null),
    useExisting: async (name, url, path) => {
      const id = name.toLowerCase();
      this.installedPorts = [...this.installedPorts.filter((p) => p.id !== id), { id, name, exe: path, sharesSaves: false, cacheBytes: null, keepsFiles: true, folder: "", active: true } as (typeof this.installedPorts)[number]];
      this.launcherSet = { exe: path, args: "", standalone: true };
      return { folder: path, tag: "local", launcher: { ...this.launcherSet }, note: "" };
    },
    useFolder: async (name, path) => {
      if (!/larp/i.test(path)) throw new Error("This is not the larp folder: it has no bin\\larp.exe and bin\\launch.ps1.");
      this.installedPorts = [...this.installedPorts.filter((p) => p.id !== "larp"), { id: "larp", name, exe: "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe", sharesSaves: true, cacheBytes: 0, keepsFiles: true }];
      this.launcherSet = { exe: "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe", args: `-NoProfile -ExecutionPolicy Bypass -File "${path}\\bin\\launch.ps1"`, standalone: true };
      return { folder: path, tag: "local", launcher: { ...this.launcherSet }, note: `Run configure.cmd in ${path} once: it asks for the game folder.` };
    },
    check: async () => [],
    list: async () => ({
      gpu: { nvidia: false, amd: true, names: ["AMD Radeon RX 9060 XT"] },
      items: [
        { name: "Port A", authors: "someone", url: "https://github.com/someone/port-a", nvidia: true, amd: true, notes: "", installable: true, local: false, supported: true },
        { name: "Port B", authors: "other", url: "https://github.com/other/port-b", nvidia: true, amd: false, notes: "green cards only", installable: false, local: false, supported: false },
        { name: "larp", authors: "cnf", url: "https://fluxer.com/channels/1/2", nvidia: true, amd: true, notes: "", installable: false, local: true, supported: true },
        { name: "Port C", authors: "third", url: "https://codeberg.org/third/port-c", nvidia: false, amd: true, notes: "", installable: true, local: false, supported: false },
      ],
      supportedNames: ["Port A", "larp"],
    }),
  };

  private savesView() {
    return { dir: this.savesDir, keep: this.savesKeep, bytes: this.savesDir ? 12_800 : null, snapshots: [...this.copies].sort((a, b) => b.at - a.at || b.id.localeCompare(a.id)).slice(0, Math.max(this.savesKeep, 1) + 1) };
  }
  private addCopy(label: string) {
    const at = Math.floor(Date.now() / 1000);
    this.copies.push({ id: `${at}-${this.copies.length}`, at, label, bytes: 12_800, files: 3 });
  }

  readonly saves: Backend["saves"] = {
    get: async () => this.savesView(),
    set: async (dir, keep) => {
      if (keep < 1 || keep > 20) throw new Error("Keep between 1 and 20 copies.");
      if (dir.trim() && !/^[a-z]:[\\/].+/i.test(dir.trim())) throw new Error("Choose a real folder.");
      this.savesDir = dir.trim();
      this.savesKeep = keep;
      return this.savesView();
    },
    snapshot: async () => {
      if (!this.savesDir) throw new Error("Choose the save folder first.");
      this.addCopy("Copy you made");
      return this.savesView();
    },
    restore: async (id) => {
      if (!this.copies.some((c) => c.id === id)) throw new Error("No such copy.");
      this.addCopy("Before putting a copy back");
      return this.savesView();
    },
    delete: async (id) => {
      this.copies = this.copies.filter((c) => c.id !== id);
      return this.savesView();
    },
  };

  readonly launcher: Backend["launcher"] = {
    get: async () => ({ ...this.launcherSet }),
    set: async (exe, args, standalone) => {
      if (exe.trim() && !/^[a-z]:\\.+\.exe$/i.test(exe.trim())) throw new Error("Choose the launcher's .exe file.");
      this.launcherSet = exe.trim() ? { exe: exe.trim(), args: args.trim(), standalone } : { exe: "", args: "", standalone: false };
      return { ...this.launcherSet };
    },
  };

  readonly account: Backend["account"] = {
    get: () => tick(this.acct),
    signIn: async () => { this.requireOnline(); this.acct = { kind: "member", handle: "marlow", offlineUntil: null }; return this.acct; },
    setBio: async (bio) => bio.trim(),
    look: async () => ({ ...this.mine }),
    setImage: async (kind, data) => { this.mine = kind === "avatar" ? { ...this.mine, avatarMode: "upload", avatar: `data:image/webp;base64,${data}` } : { ...this.mine, bannerMode: "upload", banner: `data:image/webp;base64,${data}` }; return { ...this.mine }; },
    removeImage: async (kind) => { this.mine = kind === "avatar" ? { ...this.mine, avatarMode: "auto", avatar: null } : { ...this.mine, bannerMode: "theme", banner: null }; return { ...this.mine }; },
    setLook: async (c) => { const t = c.theme ?? this.mine.theme; this.mine = { ...this.mine, avatarMode: c.avatar ?? this.mine.avatarMode, bannerMode: c.banner ?? this.mine.bannerMode, theme: t }; return { ...this.mine }; },
    signOut: async () => { this.acct = { kind: "guest" }; return this.acct; },
    signOutEverywhere: async () => {
      if (this.secLevel === "maximum" && !this.confirmed) throw new Error("confirm with your passkey first");
      this.acct = { kind: "guest" };
      return this.acct;
    },
    security: async () => ({
      level: this.secLevel, downgradeAt: null, recoveryCodesLeft: this.secLevel === "maximum" ? 10 : 0, confirmedUntil: this.confirmed ? new Date(Date.now() + 300_000).toISOString() : null,
      passkeys: this.secLevel === "maximum" ? [{ id: "k1", name: "Laptop", synced: false, createdAt: "2026-12-01T10:00:00Z", lastUsedAt: null }, { id: "k2", name: "Phone", synced: true, createdAt: "2026-12-02T10:00:00Z", lastUsedAt: "2026-12-10T10:00:00Z" }] : [],
      sessions: this.sessions.map((s) => ({ ...s })),
    }),
    endSession: async (id) => {
      if (this.secLevel === "maximum" && !this.confirmed) throw new Error("confirm with your passkey first");
      this.sessions = this.sessions.filter((s) => s.id !== id || s.current);
    },
    // in the mock the person "confirms in the browser" as soon as the code is handed out
    confirmCode: async () => { this.confirmed = true; return "mock-confirm-code"; },
    age: async () => (this.acct.kind === "guest" ? { adult: false, birthSet: true } : { ...this.born }),
    setBirth: async (year, month) => {
      if (this.born.birthSet) throw new Error("Your date of birth is already set; ask an admin to change it.");
      const now = new Date();
      if (year * 12 + month > now.getFullYear() * 12 + now.getMonth() + 1) throw new Error("That month has not happened yet.");
      this.born = { birthSet: true, adult: now.getFullYear() * 12 + now.getMonth() + 1 - (year * 12 + month) > 216 };
      return { ...this.born };
    },
  };

  readonly workshop: Backend["workshop"] = {
    projects: () => tick(structuredClone(this.projects)),
    createProject: async (title, ident, adult = false) => {
      const p: WorkshopProject = { id: `p${++this.seq}`, ident, title, folder: null, versions: [], adult, hidden: false };
      this.projects.push(p);
      return structuredClone(p);
    },
    gallery: async () => ({ items: this.galleryPaths.map((path, position) => ({ path, status: "in_review" as const, commit: "a".repeat(40), position })) }),
    setGallery: async (ident, paths) => {
      this.galleryPaths = paths;
      this.waitingGalleries = [...this.waitingGalleries.filter((g) => g.ident !== ident), { ident, creator: ident.split("/")[0]!, source: "github", repo: ident, commit: "c".repeat(40), createdAt: "2026-12-13T16:00:00Z", images: paths.map((path, n) => ({ id: "i" + n, path, size: 500_000 })) }];
    },
    deleteProject: async (ident) => { this.projects = this.projects.filter((x) => x.ident !== ident); },
    withdrawVersion: async (ident, rev, reason) => {
      if (reason.trim().length < 3) throw new Error("Say in a few words why (3 to 500 characters).");
      this.projects = this.projects.map((p) => (p.ident !== ident ? p : { ...p, versions: p.versions.map((v) => (v.rev === rev ? { ...v, status: "rejected" as const, note: "Withdrawn by you." } : v)) }));
    },
    setHidden: async (ident, hidden) => { this.projects = this.projects.map((x) => (x.ident === ident ? { ...x, hidden } : x)); },
    markAdult: async (ident) => { const p = this.projects.find((x) => x.ident === ident); if (p) p.adult = true; },
    scanFolder: async (folder): Promise<FolderScan> => ({
      folder, files: ["plugin/tide.dll", "assets/tide.pak", "README.md"],
      images: [{ path: "screenshots/coast.png", size: 84_000 }, { path: "screenshots/pier.jpg", size: 120_000 }, { path: "screenshots/night.png", size: 95_000 }, { path: "icons/128x128@2x.png", size: 5_000 }, { path: "raw/huge.png", size: 3 * 1024 * 1024 }],
      repo: { kind: "github", name: "marlow/tide-lines", prefix: "" },
      draft: { ident: "marlow/tide-lines", title: "Tide Lines", rev: "0.1.0", blurb: "By Marlow. Adds tide lines to the coast.", credits: [{ who: "Marlow", role: "author" }], licence: "MIT", class: "plugin", topics: ["visual"], target: { game: "gta6", builds: [BUILD] }, place: [{ src: "plugin/", dest: "game:/horizon/tide/" }], entry: [{ file: "plugin/tide.dll", kind: "pulse" }] },
    }),
    recentCommits: async () => ["Smoother tide lines near the pier", "Fix flicker on the coast road", "Add night variant"],
    pushedCommits: async () => [
      { sha: "4f1e".repeat(10), subject: "Pack 1.5.0", at: "2026-12-16T18:00:00+01:00" },
      { sha: "9a0c".repeat(10), subject: "Fix flicker on the coast road", at: "2026-12-15T12:00:00+01:00" },
    ],
    image: async () => ({ mime: "image/png", data: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==" }),
    setDescription: async (ident, text) => { this.descriptions.set(ident, text); },
    importRepo: async (url) => this.workshop.scanFolder(`imports/${url.split("/").pop()}`),
    creatorStatus: () => tick(structuredClone(this.creator)),
    applyCreator: async (_about, link) => {
      this.requireOnline();
      this.creator.request = { status: "pending", message: "", link, verified: null };
      return structuredClone(this.creator);
    },
    verifyForge: async (forge, link) => {
      const host = { github: "github.com", gitlab: "gitlab.com", codeberg: "codeberg.org" }[forge];
      const raw = (link ?? this.creator.request?.link ?? "").trim().replace(/\/+$/, "").replace(/\.git$/, "");
      const at = raw.toLowerCase().indexOf(`${host}/`);
      const ref = at >= 0 ? raw.slice(at + host.length + 1) : "";
      if (!ref.includes("/")) return structuredClone(this.creator);
      if (!this.creator.request) this.creator.request = { status: "approved", message: "", link: `https://${host}/${ref}`, verified: null };
      this.addRepo({ kind: forge, ref, as: "marlow" });
      return structuredClone(this.creator);
    },
    verifyRadicle: async (rid) => {
      if (this.creator.request) this.addRepo({ kind: "radicle", ref: rid, as: "did:key:z6MkMock" });
      return structuredClone(this.creator);
    },
    removeRepo: async (repo) => {
      // GitLab and Codeberg repositories are named with their forge ("gitlab:group/project"), like the server does.
      const named = (r: OwnershipProof) => (r.kind === "gitlab" || r.kind === "codeberg" ? `${r.kind}:${r.ref}` : r.ref);
      this.creator.repos = this.creator.repos.filter((r) => named(r).toLowerCase() !== repo.toLowerCase());
      return structuredClone(this.creator);
    },
    buildPack: async (folder, manifest): Promise<BuiltPack> => {
      const c = checkPack(manifest);
      if (!c.ok) throw new Error(`Manifest is invalid: ${c.issues[0]?.message}`);
      return { path: `${folder}/${c.manifest.ident.split("/")[1]}-${c.manifest.rev}.hzpack`, size: 1_200_000, sha256: SHA, fileCount: 3, repoPath: `packs/${c.manifest.ident.split("/")[1]}-${c.manifest.rev}.hzpack` };
    },
    capabilities: async () => ({ packUpload: true, repoPacks: true }),
    publishFromRepo: async (req: PublishRequest) => {
      const p = this.projects.find((x) => x.id === req.projectId);
      if (!p) throw new Error("No such project");
      const rev = req.packPath.match(/-(\d+\.\d+\.\d+[^/]*)\.hzpack$/)?.[1] ?? "1.0.0";
      if (p.versions.some((v) => v.rev === rev)) throw new Error(`Version ${rev} already exists. Raise the version number.`);
      if (req.commit !== undefined && !/^[0-9a-f]{40}$/.test(req.commit)) throw new Error("Pick a commit from the list (a full commit id).");
      p.versions.unshift({ rev, channel: req.channel, status: "in_review", note: null, at: DAY, size: 1_200_000, downloads: 0, checks: "queued" });
      this.emit("workshop", structuredClone(this.projects));
      return structuredClone(p);
    },
    publish: async (req: PublishRequest) => {
      const p = this.projects.find((x) => x.id === req.projectId);
      if (!p) throw new Error("No such project");
      const rev = req.packPath.match(/-(\d+\.\d+\.\d+[^/]*)\.hzpack$/)?.[1];
      if (!rev) throw new Error("Build the pack first.");
      if (p.versions.some((v) => v.rev === rev)) throw new Error(`Version ${rev} already exists. Raise the version number.`);
      p.versions.unshift({ rev, channel: req.channel, status: "uploading", note: null, at: DAY, size: 1_200_000, downloads: 0 });
      this.emit("workshop", structuredClone(this.projects));
      return structuredClone(p);
    },
  };

  readonly system: Backend["system"] = {
    pickFolder: () => tick("C:/Projects/tide-lines"),
    pickFile: (filters) => tick(filters.includes("hzloadout") ? "C:/Downloads/friends.hzloadout" : "C:/Downloads/tide-lines.hzpack"),
    defenderScan: () => tick({ clean: true, detail: "Windows Defender found no threats in this file." }),
    fileHash: () => tick({ sha256: "0123456789abcdef".repeat(4), size: 4_200_000 }),
    isOnline: () => tick(this.online),
    loaderWanted: async () => false,
    openUrl: async () => {},
    pendingLink: async () => null,
    notices: async () => this.notices.filter((n) => !this.noticesShown.has(n.id)),
    noticesRead: async (ids) => { ids.forEach((id) => this.noticesShown.add(id)); },
  };

  /** Messages the launcher left; tests push into it. */
  notices: LocalNotice[] = [];
  private noticesShown = new Set<number>();

  private review: StaffOverview = {
    applications: [{ id: "app-1", handle: "newcomer", about: "I make lighting and weather mods for the Gulf Coast.", link: "https://github.com/newcomer/lights", verifiedKind: "github", verifiedRef: "newcomer/lights", verifiedAs: "newcomer", createdAt: "2026-12-13T10:00:00Z" }],
    reports: [{ id: "rep-1", kind: "mod", target: "marlow/tide-lines", reason: "copyright", detail: "The textures look taken from another game.", createdAt: "2026-12-13T09:00:00Z", reporter: "visitor", status: "open", assignee: null }],
    versions: [{ id: "ver-1", ident: "marlow/tide-lines", rev: "0.2.0", channel: "release", size: 5_300_000, sha256: "ab12".repeat(16), createdAt: "2026-12-13T11:00:00Z", creator: "marlow", checks: "passed", checkRun: "https://github.com/Mod-Launcher-Horizon/horizonmods6-index/actions/runs/1", approved: 2, trusted: false, adult: false }],
  };

  private logEntries: LogEntry[] = [
    { id: "l5", at: "2026-12-13T12:40:00Z", actor: "ramiel", level: "owner", action: "version.reject", target: "kestrel/handling-lab@0.3.1", reason: "The DLL is not listed in entry." },
    { id: "l4", at: "2026-12-13T12:10:00Z", actor: "juno", level: "modder", action: "report.dismiss", target: "mod marlow/tide-lines", reason: "Original work, textures are the author's own." },
    { id: "l3", at: "2026-12-13T09:30:00Z", actor: "ramiel", level: "owner", action: "role.modder", target: "juno", reason: "" },
    { id: "l2", at: "2026-12-12T18:05:00Z", actor: "ramiel", level: "owner", action: "user.suspend", target: "copycut", reason: "Re-uploaded another creator's pack as their own." },
    { id: "l1", at: "2026-12-12T11:20:00Z", actor: "tessa", level: "admin", action: "application.reject", target: "freshface", reason: "No work to look at behind the link." },
    { id: "l0", at: "2026-12-11T12:00:00Z", actor: "ramiel", level: "owner", action: "application.approve", target: "marlow", reason: "" },
  ];
  private members: TeamMember[] = [{ handle: "ramiel", role: "staff", level: "owner", suspended: null, suspendedReason: "" }, { handle: "marlow", role: "creator", level: "", suspended: null, suspendedReason: "" }, { handle: "kestrel", role: "creator", level: "", suspended: null, suspendedReason: "" }, { handle: "copycut", role: "user", level: "", suspended: "2026-12-12T18:05:00Z", suspendedReason: "Re-uploaded another creator's pack as their own." }];

  readonly staff: Backend["staff"] = {
    overview: () => tick(structuredClone(this.review)),
    downloadVersion: async (id) => ({ path: `C:\\Users\\you\\AppData\\Roaming\\HorizonMods\\review\\${id}.zip`, sha256: "ab12".repeat(16), size: 5_300_000 }),
    revealCopy: async () => undefined,
    versionFiles: () => tick({ ident: "marlow/tide-lines", rev: "0.2.0", size: 5_300_000, sha256: "ab12".repeat(16), manifest: { licence: "MIT", class: "plugin", credits: [{ who: "Marlow", role: "author" }], needs: [], entry: [{ file: "plugin/tide.dll", kind: "pulse" }] }, files: [{ path: "pack.json", size: 1200, entry: false, code: false }, { path: "plugin/tide.dll", size: 880_000, entry: true, code: true }, { path: "assets/tide.ytd", size: 4_200_000, entry: false, code: false }], contents: false }),
    team: () => tick(structuredClone(this.members)),
    galleries: async () => structuredClone(this.waitingGalleries),
    galleryImage: async () => SAMPLE_SHOT,
    decideGallery: async (ident) => { this.waitingGalleries = this.waitingGalleries.filter((g) => g.ident !== ident); },
    markAdult: async (ident, adult, reason) => {
      this.review.versions = this.review.versions.map((v) => (v.ident === ident ? { ...v, adult } : v));
      for (const p of this.projects) if (p.ident === ident) p.adult = adult;
      this.logEntries.unshift({ id: `l${this.logEntries.length + 1}`, at: "2026-12-13T15:30:00Z", actor: "ramiel", level: "owner", action: adult ? "mod.adult" : "mod.general", target: ident, reason });
    },
    fixBirth: async (handle, _year, _month, reason) => {
      this.logEntries.unshift({ id: `l${this.logEntries.length + 1}`, at: "2026-12-13T15:40:00Z", actor: "ramiel", level: "owner", action: "user.birth", target: handle, reason });
    },
    suspend: async (handle, reason, lift) => {
      this.members = lift ? this.members.filter((m) => !(m.handle === handle && m.role === "user")).map((m) => (m.handle === handle ? { ...m, suspended: null, suspendedReason: "" } : m)) : this.members.some((m) => m.handle === handle) ? this.members.map((m) => (m.handle === handle ? { ...m, suspended: "2026-12-13T15:00:00Z", suspendedReason: reason } : m)) : [...this.members, { handle, role: "user" as const, level: "" as const, suspended: "2026-12-13T15:00:00Z", suspendedReason: reason }];
      this.logEntries.unshift({ id: `l${this.logEntries.length + 1}`, at: "2026-12-13T15:00:00Z", actor: "ramiel", level: "owner", action: lift ? "user.unsuspend" : "user.suspend", target: handle, reason });
    },
    log: async (actor, action, before) => structuredClone(this.logEntries.filter((e) => (!actor || e.actor === actor) && e.action.startsWith(action) && (!before || e.at < before))),
    setRole: async (handle, role, reason) => {
      this.logEntries.unshift({ id: `l${this.logEntries.length + 1}`, at: "2026-12-13T15:00:00Z", actor: "ramiel", level: "owner", action: `role.${role === "none" ? "remove" : role}`, target: handle, reason });
      this.members = this.members.filter((m) => m.handle !== handle);
      const base = { suspended: null, suspendedReason: "" };
      if (role === "creator") this.members.push({ handle, role: "creator", level: "", ...base });
      else if (role !== "none") this.members.push({ handle, role: "staff", level: role, ...base });
      return structuredClone(this.members);
    },
    yankVersion: async (_ident, _rev, reason) => {
      if (reason.trim().length < 3) throw new Error("Say in a few words why (3 to 500 characters).");
    },
    restoreMod: async (_ident, reason) => {
      if (reason.trim().length < 3) throw new Error("Say in a few words why (3 to 500 characters).");
    },
    requestChanges: async (id, message) => {
      if (message.trim().length < 3) throw new Error("Say what the creator should change (3 to 1000 characters).");
      this.review.versions = this.review.versions.filter((v) => v.id !== id);
      return structuredClone(this.review);
    },
    alertSeen: async (id) => {
      this.review.alerts = (this.review.alerts ?? []).filter((a) => a.id !== id);
      return structuredClone(this.review);
    },
    recheck: async (id) => {
      this.review.versions = this.review.versions.map((v) => (v.id === id ? { ...v, checks: "queued" } : v));
      return structuredClone(this.review);
    },
    decideRevocation: async (id, action, message) => {
      if (action === "reject" && message.trim().length < 3) throw new Error("Say why the revocation is rejected.");
      const me = this.acct.kind === "member" ? this.acct.handle : "";
      this.review.revocations = (this.review.revocations ?? []).flatMap((r) => {
        if (r.id !== id) return [r];
        if (action === "confirm") return [];
        if (r.requestedBy === me) throw new Error("Another moderator has to decide on a revocation you asked for.");
        return [];
      });
      return structuredClone(this.review);
    },
    revoke: async (r) => {
      if (r.emergency && (r.reason !== "malware" || r.detail.trim().length < 10)) throw new Error("Emergency revocation is for confirmed malware, with the evidence described.");
      const me = this.acct.kind === "member" ? this.acct.handle : "";
      const label = r.rev ? `${r.ident}@${r.rev}` : r.ident;
      (this.review.revocations ??= []).push({
        id: `rv-${(this.review.revocations?.length ?? 0) + 1}`, kind: r.rev ? "version" : "mod", label, reason: r.reason, detail: r.detail, ref: "", status: r.emergency ? "approved" : "requested",
        emergency: r.emergency, needsConfirmation: r.emergency, at: "2026-12-17T10:00:00Z", decidedAt: null, requestedBy: me, decidedBy: r.emergency ? me : null, confirmedBy: null,
      });
      return structuredClone(this.review);
    },
    assignReport: async (id, take) => {
      const me = this.acct.kind === "member" ? this.acct.handle : "";
      this.review.reports = this.review.reports.map((r) => (r.id === id ? { ...r, status: take ? "triaged" : "open", assignee: take ? me : null } : r));
      return structuredClone(this.review);
    },
    decide: async (kind, id, approve, message, scan) => {
      if (kind === "report" && message.trim().length < 3) throw new Error(approve ? "Say what was done about the report." : "Say why the report is fine.");
      // Like the server: a version is published only with the reviewer's clean scan.
      if (kind === "version" && approve && scan?.verdict !== "clean") throw new Error(scan ? "The scan found something, so this version cannot be published." : "Scan your copy of the pack first (Windows Defender or VirusTotal).");
      if (kind === "application") this.review.applications = this.review.applications.filter((a) => a.id !== id);
      else if (kind === "report") this.review.reports = this.review.reports.filter((r) => r.id !== id);
      else this.review.versions = this.review.versions.filter((v) => v.id !== id);
      return structuredClone(this.review);
    },
  };
}
