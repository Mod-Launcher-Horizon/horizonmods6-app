import { createContext, useContext } from "react";
import { createStore, useStore, type StoreApi } from "zustand";
import type { ModDetail } from "@horizon/contracts";
import { externalKey, markTold, newToThem, readHave, type ExternalNeed } from "../lib/externalNeeds";
import { agreeToCode, chainOf, unagreedCode } from "../lib/needs";
import { readSettled, settle, writeSettled } from "../lib/settled";
import type { AgeStatus,
  Account, Backend, Clash, GameStatus, LaunchMode, LaunchState, LibraryMod, Loadout, SequenceState, Settings, Transfer, UpdatePolicy, WorkshopProject, WorkshopStatus, ModUpdate, UpdateReport } from "../ipc/contract";

/** `sticky`: stays until closed (messages the launcher left while no one was looking). */
export type Toast = { id: number; kind: "info" | "ok" | "error"; text: string; sticky?: boolean; /** One thing to do about it, right there. */ action?: { label: string; run(): void } };

type Item = { ident: string; rev?: string };
/** A mod that comes along, in the newest version every mod that needs it accepts. */
type Needed = { ident: string; title: string; rev: string; ranges: string[] };
/** Several asked for at once: say how many went in, also when it is one. */
const COUNTED = "counted";
export type InstallAsk = { key: string; title: string; items: Item[]; needs: Needed[]; /** Needed mods for adults, which this person is not shown. */ adult: number; external: ExternalNeed[]; closed: string[]; code: string[]; done?: string };

export type AppState = {
  ready: boolean;
  online: boolean;
  game: GameStatus | null;
  mods: LibraryMod[];
  sequence: SequenceState;
  loadouts: Loadout[];
  transfers: Transfer[];
  settings: Settings | null;
  account: Account;
  /** Set once the signed-in account has been asked; null for guests and until known. */
  age: AgeStatus | null;
  setAge(age: AgeStatus | null): void;
  launch: LaunchState;
  /** A game played with mods has just closed: worth asking whether it crashed. */
  modsPlayed: boolean;
  answeredCrash(): void;
  projects: WorkshopProject[];
  toasts: Toast[];
  /** File clashes the person has decided on (lib/settled.ts). */
  settled: string[];
  settleClash(clash: Clash, on: boolean): void;
  /** Mod updates that can be installed, for the badge; null until checked. */
  updatesReady: number | null;
  /** The updates that count in `updatesReady`; Home names them. */
  updatable: ModUpdate[];
  /** Publish tokens just made and not yet dismissed, by mod. The server never says one again. */
  newTokens: Record<string, { id: string; name: string; token: string }>;
  keepToken(ident: string, made: { id: string; name: string; token: string } | null): void;
  /** Forgets them all: a sign-in was ended, which ends every publish token. */
  forgetTokens(): void;
  /** Mods waiting for a yes before their unreviewed program is switched on. */
  codeAsk: { ident: string; title: string; code: string[]; /** A loadout already has it on. */ isOn?: boolean }[];
  answerCode(ident: string, yes: boolean): void;
  /** The app's own update while it downloads. */
  updating: { done: number; total: number } | null;
  updateApp(): Promise<void>;
  /** An action the server refused until the passkey is checked on the website; retry runs it again. */
  passkeyAsk: { retry(): Promise<unknown> } | null;
  selected: string | null;
  paletteOpen: boolean;
  setPalette(open: boolean): void;
  select(ident: string | null): void;
  /** Set while a mod should be brought on screen; the shell goes to the Garage and clears it. */
  reveal: string | null;
  show(ident: string | null): void;
  toast(kind: Toast["kind"], text: string, sticky?: boolean, action?: Toast["action"]): void;
  dismissToast(id: number): void;
  refresh(): Promise<void>;
  /** Runs a backend call; failures become a toast instead of an unhandled rejection. */
  act<T>(fn: () => Promise<T>, okText?: string): Promise<T | undefined>;
  /** Switching on also switches on what the mod needs. */
  setEnabled(ident: string, on: boolean): Promise<void>;
  uninstall(...idents: string[]): Promise<void>;
  pin(ident: string, rev: string | null): Promise<void>;
  /** Gets a mod (or one version of it) with what it needs; asks first when there is something to know. */
  installFromCatalog(ident: string, rev?: string, done?: string): Promise<void>;
  /** The same for several at once (a bundle), asked about once. */
  installMany(idents: string[]): Promise<void>;
  /** Installs waiting for a yes: other mods come along, something is needed from outside, or the source is not published. */
  installAsks: InstallAsk[];
  answerInstall(key: string, yes: boolean): void;
  /** Installs a `.hzpack` from disk; false when it could not be installed. */
  installFile(path: string): Promise<boolean>;
  setSequence(order: string[], locked: string[]): Promise<void>;
  autoSort(): Promise<void>;
  launchGame(mode: LaunchMode): Promise<void>;
  resetToStock(): Promise<void>;
  activateLoadout(id: string): Promise<void>;
  updateSettings(patch: Partial<Settings>): Promise<void>;
  setUpdatePolicy(ident: string, policy: UpdatePolicy): Promise<void>;
};

const emptySeq: SequenceState = { order: [], locked: [], clashes: [] };
let nextToast = 1;

/** However a mod got here (an update, a file), what it needs from outside is said once. */
function tellExternal(app: AppState, mods: LibraryMod[]) {
  for (const m of mods) {
    const fresh = newToThem(m.externalNeeds ?? []);
    if (fresh.length > 0) app.toast("info", `${m.title} needs ${fresh.map((n) => n.name).join(", ")} from outside HorizonMods.`, true, { label: "Show", run: () => app.show(m.ident) });
  }
}

/** What the last update check means for the app: a mod set to Never is not counted. */
export const updatesFound = (r: UpdateReport) => {
  const updatable = r.mods.filter((m) => m.compatible && m.policy !== "never");
  return { updatesReady: updatable.length, updatable };
};

export function createAppStore(backend: Backend): StoreApi<AppState> {
  let gameEvents = 0;
  backend.on("game", () => { gameEvents++; });
  backend.on("appUpdate", (updating) => { if (store.getState().updating) store.setState({ updating }); });
  const store = createStore<AppState>((set, get) => {
    const act: AppState["act"] = async (fn, okText) => {
      try {
        const r = await fn();
        if (okText) get().toast("ok", okText);
        return r;
      } catch (e) {
        const text = e instanceof Error ? e.message : String(e);
        if (/confirm with your passkey/i.test(text)) set({ passkeyAsk: { retry: () => act(fn, okText) } });
        else get().toast("error", text);
        return undefined;
      }
    };
    const reload = async () => {
      // The game's status does not wait for the library, and an answer asked for before the last "game" event is older than
      // that event (at start: "no game", from before the scan that found it), so it is dropped.
      const asked = gameEvents;
      const status = backend.game.status().then((game) => { if (asked === gameEvents) set({ game }); });
      const [mods, sequence, loadouts] = await Promise.all([backend.library.list(), backend.sequence.get(), backend.loadouts.list(), status]);
      set({ mods, sequence, loadouts });
      tellExternal(get(), mods);
    };
    const busy = (id: string) => get().mods.some((m) => m.ident === id) || get().transfers.some((t) => t.ident === id && ["queued", "active", "paused", "verifying"].includes(t.state));
    /** Queues the mods and what they need; the launch would be refused without them. */
    const installAll = async (items: Item[], needs: Needed[], done?: string) => {
      let got = 0, extra = 0;
      for (const i of items) if (await act(async () => { await (i.rev === undefined ? backend.catalog.install(i.ident) : backend.catalog.install(i.ident, i.rev)); return true; })) got++;
      if (got === 0) return;
      for (const n of needs) if (!busy(n.ident) && (await act(async () => { await backend.catalog.install(n.ident, n.rev); return true; }))) extra++;
      const added = done === COUNTED || items.length > 1 ? `Added ${got} ${got === 1 ? "mod" : "mods"} to Transfers` : "Added to Transfers";
      get().toast("ok", extra === 0 ? (done && done !== COUNTED ? done : added) : `${added}, with ${extra} ${extra === 1 ? "mod" : "mods"} ${got === 1 ? "it needs" : "they need"}`);
    };
    /** Being read right now, so a second click does not start over. */
    const reading = new Set<string>();
    const request = async (items: Item[], done?: string) => {
      const key = items.map((i) => `${i.ident}@${i.rev ?? ""}`).join(" ");
      if (items.length === 0 || reading.has(key) || get().installAsks.some((a) => a.key === key)) return;
      reading.add(key);
      try {
        const needs: Needed[] = [];
        let adult = 0;
        /** What the others here accept of a mod that was itself asked for. */
        const limits = new Map<string, string[]>();
        const external = new Map<string, ExternalNeed>();
        const closed: string[] = [];
        const code: string[] = [];
        const seen = new Set(items.map((i) => i.ident));
        const own: string[] = [], wanted: Item[] = [], unread: string[] = [];
        // One item and everything it needs. A page that can't be read leaves that item out: what it needs would be neither brought nor said.
        const collect = async (item: Item) => {
          const found = { needs: [] as Needed[], adult: 0, external: new Map<string, ExternalNeed>(), closed: [] as string[], code: [] as string[], seen: new Set(seen) };
          const walk = async (id: string, rev?: string, by?: string): Promise<string | undefined> => {
            const page = await act(() => backend.catalog.detail(id).catch((e: unknown) => { throw by === undefined ? e : new Error(`${by} needs ${id}, and its page could not be opened: ${e instanceof Error ? e.message : String(e)}`); }));
            if (!page) return undefined;
            // another version than the offered one may need other things; an older server says only what the newest needs
            const at = rev === undefined ? undefined : page.versions.find((v) => v.rev === rev)?.requires;
            const d = at ? { title: page.title, needs: at.needs, externalNeeds: at.externalNeeds, closedSource: at.closedSource } : (page as ModDetail & { closedSource?: boolean });
            if (d.closedSource) found.closed.push(d.title);
            // it runs with the game: said before it is installed, also from a card
            if (page.class === "plugin" || page.class === "hook" || (page.permissions?.length ?? 0) > 0) found.code.push(d.title);
            if (rev === undefined || rev === page.latestRev) found.adult += (page as { adultNeeds?: number }).adultNeeds ?? 0;
            for (const e of d.externalNeeds ?? []) found.external.set(externalKey(e), e);
            for (const n of d.needs) {
              const known = [...needs, ...found.needs].find((x) => x.ident === n.ident);
              if (items.some((i) => i.ident === n.ident)) limits.set(n.ident, [...(limits.get(n.ident) ?? []), n.range]);
              if (known ? known.ranges.includes(n.range) : found.seen.has(n.ident) || busy(n.ident)) continue;
              const ranges = [...(known?.ranges ?? []), n.range];
              const rev = await act(async () => {
                const fits = await backend.catalog.fitting(n.ident, ranges);
                if (fits === null && !known) throw new Error(`${d.title} needs ${n.ident}${n.range === "*" ? ", which is not offered (any more)" : ` in version ${n.range}, and no such version is offered`}.`);
                return fits ?? known!.rev; // no version suits both: the Garage says so, and one of them can be used
              });
              if (rev === undefined) return undefined;
              const entry = known ?? { ident: n.ident, title: n.ident, rev: "", ranges };
              if (!known) found.needs.push(entry);
              found.seen.add(n.ident);
              entry.ranges = ranges;
              if (entry.rev === rev) continue;
              entry.rev = rev;
              const title = await walk(n.ident, rev, d.title);
              if (title === undefined) return undefined;
              entry.title = title;
            }
            return d.title;
          };
          const title = await walk(item.ident, item.rev);
          if (title === undefined) return void unread.push(item.ident);
          own.push(title);
          wanted.push(item);
          needs.push(...found.needs);
          adult += found.adult;
          closed.push(...found.closed);
          code.push(...found.code);
          for (const [k, e] of found.external) external.set(k, e);
          for (const id of found.seen) seen.add(id);
        };
        for (const i of items) await collect(i);
        if (wanted.length === 0) return;
        for (const [k, i] of wanted.entries()) {
          const ranges = i.rev === undefined ? limits.get(i.ident) : undefined;
          const rev = ranges && (await act(() => backend.catalog.fitting(i.ident, ranges)));
          if (rev) wanted[k] = { ...i, rev };
        }
        if (unread.length > 0) get().toast("error", `Left out, because its page or something it needs is not there: ${unread.join(", ")}`);
        const have = readHave();
        const missing = [...external].filter(([k]) => !have.includes(k)).map(([, e]) => e);
        if (needs.length === 0 && adult === 0 && missing.length === 0 && closed.length === 0 && code.length === 0) await installAll(wanted, [], done);
        else set((s) => ({ installAsks: [...s.installAsks, { key, title: own.length === 1 ? own[0]! : `${own.length} mods`, items: wanted, needs, adult, external: missing, closed, code, done }] }));
      } finally {
        reading.delete(key);
      }
    };

    /** Installs a mod that switched-on ones need, in the version they accept. */
    const getFitting = async (ident: string) => {
      const rev = await act(async () => {
        const fits = await backend.catalog.fitting(ident, []);
        if (fits === null) throw new Error(`${ident} is not offered (any more).`);
        return fits;
      });
      if (rev !== undefined) await request([{ ident, rev }]);
    };

    return {
      ready: false, online: true, game: null, mods: [], sequence: emptySeq, loadouts: [], transfers: [], settings: null,
      account: { kind: "guest" }, age: null, setAge: (age) => set({ age }), launch: { phase: "idle", mode: null, message: "", suspect: null }, modsPlayed: false, answeredCrash: () => set({ modsPlayed: false }), projects: [], toasts: [], settled: readSettled(), updatesReady: null, updatable: [], codeAsk: [], updating: null, installAsks: [], passkeyAsk: null, selected: null, paletteOpen: false,
      newTokens: {},
      forgetTokens: () => set({ newTokens: {} }),
      keepToken: (ident, made) => set((s) => { const next = { ...s.newTokens }; if (made) next[ident] = made; else delete next[ident]; return { newTokens: next }; }),
      setPalette: (paletteOpen) => set({ paletteOpen }),
      select: (selected) => set({ selected }),
      reveal: null,
      show: (reveal) => set(reveal === null ? { reveal } : { reveal, selected: reveal }),
      // Only passing messages make room for a new one: a sticky one stays until the person closes it.
      settleClash: (clash, on) => { const settled = settle(clash, get().settled, on); writeSettled(settled); set({ settled }); },
      toast: (kind, text, sticky, action) => set((s) => {
        // errors stay until closed, so later messages must not push them out either
        const passing = s.toasts.filter((t) => !t.sticky && t.kind !== "error").slice(-3);
        const errors = s.toasts.filter((t) => !t.sticky && t.kind === "error" && t.text !== text).slice(-4);
        return { toasts: [...s.toasts.filter((t) => t.sticky || passing.includes(t) || errors.includes(t)), { id: nextToast++, kind, text, sticky, action }] };
      }),
      dismissToast: (id) => set((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })),
      act,
      refresh: async () => {
        // The projects come from the server, which may be slow or away: nothing waits for them.
        void backend.workshop.projects().then((projects) => set({ projects }), () => undefined);
        const [settings, transfers, launch, online] = await Promise.all([
          backend.settings.get(), backend.transfers.list(), backend.apply.launchState(), backend.system.isOnline(),
        ]);
        // Asked last: the server may have ended the session while it answered the calls above.
        const account = await backend.account.get();
        set({ settings, account, transfers, launch, online });
        // Looking at the sign-ins is what raises the "new sign-in" notice; failing to reach the server is not worth a message.
        if (account.kind === "member") void backend.account.security().catch(() => undefined);
        await reload();
        set({ ready: true });
      },
      setEnabled: async (ident, on) => {
        const mods = get().mods;
        const mod = mods.find((m) => m.ident === ident);
        if (!on || !mod) { await act(() => backend.library.setEnabled(ident, on)); await reload(); return; }
        const { off, missing } = chainOf(ident, mods);
        const code = unagreedCode([...off, mod]);
        if (code.length > 0) {
          if (!get().codeAsk.some((a) => a.ident === ident)) set((s) => ({ codeAsk: [...s.codeAsk, { ident, title: mod.title, code: code.map((m) => m.title) }] }));
          return;
        }
        for (const m of [...off, mod]) if (!(await act(() => backend.library.setEnabled(m.ident, true).then(() => true)))) { await reload(); return; }
        await reload();
        if (off.length > 0) get().toast("info", `Also turned on ${off.map((m) => m.title).join(", ")}, which ${mod.title} needs.`);
        if (missing.length > 0) get().toast("error", `${mod.title} needs ${missing.join(", ")}, which ${missing.length === 1 ? "is" : "are"} not installed.`, false, { label: missing.length === 1 ? "Get it" : "Get them", run: () => { for (const m of missing) void getFitting(m); } });
      },
      answerCode: (ident, yes) => {
        const ask = get().codeAsk.find((a) => a.ident === ident);
        if (!ask) return;
        set((s) => ({ codeAsk: s.codeAsk.filter((a) => a !== ask) }));
        const { mods } = get();
        const mod = mods.find((m) => m.ident === ident);
        if (ask.isOn && !yes) { void get().setEnabled(ident, false); return; }
        if (!yes || !mod) return;
        agreeToCode(unagreedCode([...chainOf(ident, mods).off, mod]));
        if (!ask.isOn) void get().setEnabled(ident, true);
      },
      updateApp: async () => {
        if (get().updating) return;
        set({ updating: { done: 0, total: 0 } });
        await act(() => backend.updates.applyApp());
        set({ updating: null });
      },
      uninstall: async (...idents) => {
        let gone = 0;
        for (const ident of idents) {
          if (!(await act(() => backend.library.uninstall(ident).then(() => true)))) continue;
          gone++;
          set((s) => ({ selected: s.selected === ident ? null : s.selected }));
        }
        if (gone > 0) get().toast("ok", idents.length === 1 ? "Uninstalled" : `${gone} ${gone === 1 ? "mod" : "mods"} uninstalled`);
        await reload();
      },
      pin: async (ident, rev) => { await act(() => backend.library.pinVersion(ident, rev), rev ? `Pinned to ${rev}` : "Unpinned"); await reload(); },
      installFile: async (path) => {
        const m = await act(() => backend.library.installFromFile(path));
        if (!m) return false;
        if (m.enabled) get().toast("ok", `${m.title} installed from file`);
        else get().toast("ok", `${m.title} installed from file. It is switched off.`, false, { label: "Turn on", run: () => void get().setEnabled(m.ident, true) });
        return true;
      },
      installFromCatalog: (ident, rev, done) => request([rev === undefined ? { ident } : { ident, rev }], done),
      installMany: (idents) => request(idents.map((ident) => ({ ident })), COUNTED),
      answerInstall: (key, yes) => {
        const ask = get().installAsks.find((a) => a.key === key);
        if (!ask) return;
        set((s) => ({ installAsks: s.installAsks.filter((a) => a !== ask) }));
        if (yes) markTold(ask.external);
        if (yes) void installAll(ask.items, ask.needs, ask.done);
      },
      setSequence: async (order, locked) => { const sequence = await act(() => backend.sequence.set(order, locked)); if (sequence) set({ sequence }); },
      autoSort: async () => { const sequence = await act(() => backend.sequence.autoSort(), "Sequence sorted"); if (sequence) set({ sequence }); },
      launchGame: async (mode) => { await act(() => backend.apply.launch(mode)); await reload(); },
      resetToStock: async () => { const left = await act(() => backend.apply.resetToStock());
        if (left?.length) get().toast("error", `Not everything is back to stock. ${left.join(" ")}`, true);
        else if (left) get().toast("ok", "Reset to stock. The game files are original again.");
        await reload(); },
      activateLoadout: async (id) => { await act(() => backend.loadouts.activate(id), "Loadout switched"); await reload();
        // a loadout may come from somebody else and have a program on that was never agreed to here
        const on = unagreedCode(get().mods.filter((m) => m.enabled));
        set({ codeAsk: on.map((m) => ({ ident: m.ident, title: m.title, code: [m.title], isOn: true })) });
      },
      updateSettings: async (patch) => { const settings = await act(() => backend.settings.update(patch)); if (settings) set({ settings }); },
      setUpdatePolicy: async (ident, policy) => { await act(() => backend.updates.setPolicy(ident, policy)); },
    };
  });

  const s = store;
  backend.on("transfers", (transfers) => {
    const finished = transfers.filter((t) => t.state === "done" && s.getState().transfers.find((o) => o.id === t.id)?.state !== "done");
    s.setState({ transfers });
    if (finished.length > 0) {
      void Promise.all([backend.library.list(), backend.sequence.get()]).then(([mods, sequence]) => {
        s.setState({ mods, sequence });
        const got = finished.map((t) => mods.find((m) => m.ident === t.ident)).filter((m) => m !== undefined);
        // a new mod arrives switched off: say so where the person is looking, and let them switch it on there
        const off = got.filter((m) => !m.enabled && !m.revoked);
        const text = got.length === 1 ? `${got[0]!.title} downloaded` : "Download finished";
        if (off.length !== 1 || got.length !== 1) s.getState().toast("ok", text);
        else s.getState().toast("ok", `${text}. It is switched off.`, false, { label: "Turn on", run: () => void s.getState().setEnabled(off[0]!.ident, true) });
        tellExternal(s.getState(), mods);
      }, () => s.getState().toast("ok", "Download finished"));
    }
  });
  backend.on("game", (game) => {
    const before = s.getState().game?.activeId;
    s.setState({ game });
    // Mods that are on and the loadouts belong to the active game: when it changes (or is found only after the first
    // load, at start), what the app showed was another game's.
    if (game.activeId !== before) {
      void Promise.all([backend.library.list(), backend.sequence.get(), backend.loadouts.list()])
        .then(([mods, sequence, loadouts]) => s.setState({ mods, sequence, loadouts }), () => undefined);
    }
  });
  // The idle that follows a game no longer says how it was started: the running state before it did.
  backend.on("launch", (launch) => s.setState((now) => ({ launch, modsPlayed: launch.phase === "idle" ? now.modsPlayed || (now.launch.phase === "running" && now.launch.mode === "modded") : false })));
  // A review that finishes while the app is open is worth a word, whatever screen is showing.
  const DECIDED: Partial<Record<WorkshopStatus, string>> = { published: "is live in Discover", changes_requested: "needs changes", rejected: "was not accepted" };
  backend.on("workshop", (projects) => {
    const before = new Map(s.getState().projects.flatMap((p) => p.versions.map((v) => [`${p.ident}@${v.rev}`, v.status] as const)));
    for (const p of projects) {
      for (const v of p.versions) {
        const was = before.get(`${p.ident}@${v.rev}`);
        const text = DECIDED[v.status];
        if (was && text && (was === "uploading" || was === "processing" || was === "in_review")) s.getState().toast(v.status === "published" ? "ok" : "error", `${p.title} ${v.rev} ${text}`);
      }
    }
    s.setState({ projects });
  });
  backend.on("online", (online) => s.setState({ online }));
  backend.on("library", () => void Promise.all([backend.library.list(), backend.sequence.get()]).then(([mods, sequence]) => {
    s.setState({ mods, sequence });
    const { updatable } = s.getState();
    const left = updatable.filter((u) => !mods.some((m) => m.ident === u.ident && m.rev === u.to));
    if (left.length !== updatable.length) s.setState({ updatable: left, updatesReady: left.length });
    tellExternal(s.getState(), mods);
  }, () => undefined));
  // Being logged out is said by the message the launcher leaves for it (Shell), which also covers the start of the app.
  backend.on("account", (account) => {
    s.setState({ account });
    // one account's secrets do not stay for the next
    if (account.kind !== "member") s.setState({ newTokens: {} });
    if (account.kind === "member") s.getState().toast("ok", `Signed in as ${account.handle}`);
  });
  return store;
}

export const StoreContext = createContext<{ store: StoreApi<AppState>; backend: Backend } | null>(null);

function ctx() {
  const c = useContext(StoreContext);
  if (!c) throw new Error("StoreContext missing");
  return c;
}
export const useBackend = () => ctx().backend;
export function useApp<T>(selector: (s: AppState) => T): T { return useStore(ctx().store, selector); }
export const useAppStore = () => ctx().store;
