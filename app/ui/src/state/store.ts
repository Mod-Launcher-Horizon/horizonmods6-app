import { createContext, useContext } from "react";
import { createStore, useStore, type StoreApi } from "zustand";
import type { ModDetail } from "@horizon/contracts";
import { readHave, type ExternalNeed } from "../lib/externalNeeds";
import { agreeToCode, chainOf, unagreedCode } from "../lib/needs";
import { readSettled, settle, writeSettled } from "../lib/settled";
import type { AgeStatus,
  Account, Backend, Clash, GameStatus, LaunchMode, LaunchState, LibraryMod, Loadout, SequenceState, Settings, Transfer, UpdatePolicy, WorkshopProject, WorkshopStatus,
} from "../ipc/contract";

/** `sticky`: stays until closed (messages the launcher left while no one was looking). */
export type Toast = { id: number; kind: "info" | "ok" | "error"; text: string; sticky?: boolean; /** One thing to do about it, right there. */ action?: { label: string; run(): void } };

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
  projects: WorkshopProject[];
  toasts: Toast[];
  /** File clashes the person has decided on (lib/settled.ts). */
  settled: string[];
  settleClash(clash: Clash, on: boolean): void;
  /** Mod updates that can be installed, for the badge; null until checked. */
  updatesReady: number | null;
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
  toast(kind: Toast["kind"], text: string, sticky?: boolean, action?: Toast["action"]): void;
  dismissToast(id: number): void;
  refresh(): Promise<void>;
  /** Runs a backend call; failures become a toast instead of an unhandled rejection. */
  act<T>(fn: () => Promise<T>, okText?: string): Promise<T | undefined>;
  /** Switching on also switches on what the mod needs. */
  setEnabled(ident: string, on: boolean): Promise<void>;
  uninstall(...idents: string[]): Promise<void>;
  pin(ident: string, rev: string | null): Promise<void>;
  installFromCatalog(ident: string): Promise<void>;
  /** A mod waiting for a yes because it needs other mods, or something from outside HorizonMods. */
  installAsk: { ident: string; title: string; needs: { ident: string; title: string }[]; external: ExternalNeed[] } | null;
  answerInstall(yes: boolean): void;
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
    };
    /** Queues a mod and what it needs; the launch would be refused without them. */
    const installAll = async (ident: string, needs: string[]) => {
      if (!(await act(() => backend.catalog.install(ident)))) return;
      let extra = 0;
      for (const n of needs) if (await act(() => backend.catalog.install(n))) extra++;
      get().toast("ok", extra === 0 ? "Added to Transfers" : `Added to Transfers, with ${extra} ${extra === 1 ? "mod" : "mods"} it needs`);
    };
    return {
      ready: false, online: true, game: null, mods: [], sequence: emptySeq, loadouts: [], transfers: [], settings: null,
      account: { kind: "guest" }, age: null, setAge: (age) => set({ age }), launch: { phase: "idle", mode: null, message: "", suspect: null }, projects: [], toasts: [], settled: readSettled(), updatesReady: null, codeAsk: [], updating: null, installAsk: null, passkeyAsk: null, selected: null, paletteOpen: false,
      setPalette: (paletteOpen) => set({ paletteOpen }),
      select: (selected) => set({ selected }),
      // Only passing messages make room for a new one: a sticky one stays until the person closes it.
      settleClash: (clash, on) => { const settled = settle(clash, get().settled, on); writeSettled(settled); set({ settled }); },
      toast: (kind, text, sticky, action) => set((s) => {
        const passing = s.toasts.filter((t) => !t.sticky).slice(-3);
        return { toasts: [...s.toasts.filter((t) => t.sticky || passing.includes(t)), { id: nextToast++, kind, text, sticky, action }] };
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
        if (missing.length > 0) get().toast("error", `${mod.title} needs ${missing.join(", ")}, which ${missing.length === 1 ? "is" : "are"} not installed.`, false, { label: missing.length === 1 ? "Get it" : "Get them", run: () => { for (const m of missing) void get().installFromCatalog(m); } });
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
      installFromCatalog: async (ident) => {
        const busy = (id: string) => get().mods.some((m) => m.ident === id) || get().transfers.some((t) => t.ident === id && ["queued", "active", "paused", "verifying"].includes(t.state));
        // what it needs, and what that needs; an unreadable page asks nothing, and the install itself says what is wrong
        const read = (id: string) => backend.catalog.detail(id).then((d) => d, () => null);
        const top = await read(ident);
        const needs: { ident: string; title: string }[] = [];
        const external = new Map<string, ExternalNeed>();
        const seen = new Set([ident]);
        const walk = async (d: ModDetail | null): Promise<void> => {
          for (const e of d?.externalNeeds ?? []) external.set(e.url, e);
          for (const n of d?.needs ?? []) {
            if (seen.has(n.ident) || busy(n.ident)) continue;
            seen.add(n.ident);
            const next = await read(n.ident);
            needs.push({ ident: n.ident, title: next?.title ?? n.ident });
            await walk(next);
          }
        };
        await walk(top);
        const have = readHave();
        const missing = [...external.values()].filter((e) => !have.includes(e.url));
        if (needs.length === 0 && missing.length === 0) await installAll(ident, []);
        else set({ installAsk: { ident, title: top?.title ?? ident, needs, external: missing } });
      },
      answerInstall: (yes) => {
        const ask = get().installAsk;
        if (!ask) return;
        set({ installAsk: null });
        if (yes) void installAll(ask.ident, ask.needs.map((n) => n.ident));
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
  backend.on("launch", (launch) => s.setState({ launch }));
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
  backend.on("library", () => void Promise.all([backend.library.list(), backend.sequence.get()]).then(([mods, sequence]) => s.setState({ mods, sequence }), () => undefined));
  // Being logged out is said by the message the launcher leaves for it (Shell), which also covers the start of the app.
  backend.on("account", (account) => {
    s.setState({ account });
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
