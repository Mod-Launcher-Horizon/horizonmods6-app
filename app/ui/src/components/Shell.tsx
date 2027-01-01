import { lacks } from "../lib/needs";
import { useOpenClashes } from "../lib/settled";
import { moves, useChanged } from "../lib/motion";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { NavLink, Outlet, useLocation, useNavigate } from "react-router";
import { useApp, useAppStore, useBackend, updatesFound } from "../state/store";
import { NotesBell } from "./NotesBell";
import { GameIcon } from "./ui";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { hzpackPaths } from "../lib/files";
import { IS_DESKTOP, WindowControls } from "./WindowControls";
import type { Toast } from "../state/store";
import { ErrorBoundary } from "./ErrorBoundary";
import { Icon } from "./icons";
import { Palette } from "./Palette";
import { TOUR_EVENT, TOUR_KEY, Tour } from "./Tour";
import { PORTS_EVENT, GamePortsModal } from "./GamePorts";
import { PortUpdates } from "./PortUpdates";
import { CodeAsk } from "./CodeAsk";
import { InstallAsk } from "./InstallAsk";
import { UpdateApp } from "./UpdateApp";
import { PasskeyAsk } from "./PasskeyAsk";
import type { IndexStatus, PortUpdate } from "../ipc/contract";

const TABS = [
  { to: "/", label: "Home" },
  { to: "/discover", label: "Discover" },
  { to: "/garage", label: "Garage" },
  { to: "/workshop", label: "Workshop" },
] as const;
const TOOLS = [
  { to: "/sequence", label: "Sequence" },
  { to: "/loadouts", label: "Loadouts" },
  { to: "/updates", label: "Updates" },
  { to: "/transfers", label: "Transfers" },
] as const;
/** A number beside a tool: it hops when it changes. */
function Count({ n }: { n: number }) {
  const changed = useChanged(n);
  return n ? <span key={changed} className={`mono muted${changed ? " bump" : ""}`}>{n}</span> : null;
}

const PAGE_TITLE = [...TABS, ...TOOLS].filter((t) => t.to !== "/").map((t) => [t.to, t.label] as const).concat([["/settings", "Settings"], ["/sign-in", "Account"], ["/creator", "Creator"], ["/bundle", "Bundle"]] as never[]);
// Store-like pages use the full width; library-like pages get the left list.
const WIDE = ["/discover", "/workshop"];

const TOAST_ICON = { ok: "check", error: "alert", info: "info" } as const;

/**
 * A notification: gone by itself after a few seconds (errors stay longer), and it waits while the pointer or focus is on it.
 * A sticky one stays until closed.
 */
function ToastItem({ t, onDismiss }: { t: Toast; onDismiss(): void }) {
  const [hold, setHold] = useState(false);
  const close = useRef(onDismiss);
  close.current = onDismiss;
  const [leaving, setLeaving] = useState(false);
  /** It folds away before it goes; where nothing moves it goes at once. */
  const leave = () => { if (!moves()) return close.current(); setLeaving(true); window.setTimeout(() => close.current(), 160); };
  const go = useRef(leave);
  go.current = leave;
  useEffect(() => {
    if (hold || t.sticky || t.kind === "error") return;
    const id = window.setTimeout(() => go.current(), t.action ? 10_000 : 5_000);
    return () => window.clearTimeout(id);
  }, [hold, t.id, t.kind, t.sticky, t.action]);
  return (
    <div className={`toast toast-${t.kind}${leaving ? " leaving" : ""}`} onMouseEnter={() => setHold(true)} onMouseLeave={() => setHold(false)} onFocus={() => setHold(true)} onBlur={() => setHold(false)}>
      <span className="toast-ico" aria-hidden="true"><Icon name={TOAST_ICON[t.kind]} /></span>
      <span className="toast-text">{t.text}</span>
      {t.action && <button type="button" className="btn btn-s" onClick={() => { t.action?.run(); leave(); }}>{t.action.label}</button>}
      <button type="button" className="icon-btn toast-x" onClick={leave} aria-label="Dismiss notification" title="Dismiss"><Icon name="x" size={14} /></button>
    </div>
  );
}

export const LAUNCH_LABEL = { modded: "Launch with mods", stock: "Launch stock", safe: "Safe launch" } as const;

function useShortcuts() {
  const navigate = useNavigate();
  const setPalette = useApp((s) => s.setPalette);
  const refresh = useApp((s) => s.refresh);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") { e.preventDefault(); setPalette(true); }
      else if ((e.ctrlKey || e.metaKey) && e.key === ",") { e.preventDefault(); navigate("/settings"); }
      else if (e.key === "F5") { e.preventDefault(); void refresh(); }
      else if (e.altKey && e.key === "ArrowLeft") { e.preventDefault(); navigate(-1); }
      else if (e.altKey && e.key === "ArrowRight") { e.preventDefault(); navigate(1); }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [navigate, setPalette, refresh]);
}

/** How long an answer about updates holds while the window stays open. */
const CHECK_EVERY = 6 * 3600_000;

/** Runs `look` in `first` ms and again whenever its last answer is that old, every ten minutes until there is one. Returns what stops it. */
function keepLooking(look: () => Promise<void>, first: number): () => void {
  let last = 0, asking = false;
  const go = () => {
    if (asking) return;
    asking = true;
    look().then(() => { last = Date.now(); }, () => undefined).finally(() => { asking = false; });
  };
  const t = setTimeout(go, first);
  const every = window.setInterval(() => { if (Date.now() - last > CHECK_EVERY) go(); }, 10 * 60_000);
  return () => { clearTimeout(t); window.clearInterval(every); };
}

export function Shell() {
  useShortcuts();
  const [tour, setTour] = useState(false);
  // first start: offer the tour once; Settings can replay it
  useEffect(() => {
    if (!globalThis.localStorage?.getItem(TOUR_KEY)) { const t = setTimeout(() => setTour(true), 700); return () => clearTimeout(t); }
  }, []);
  useEffect(() => {
    const open = () => setTour(true);
    window.addEventListener(TOUR_EVENT, open);
    return () => window.removeEventListener(TOUR_EVENT, open);
  }, []);
  const backend = useBackend();
  const store = useAppStore();
  const [loaders, setLoaders] = useState(false);
  const [appUpdate, setAppUpdate] = useState<{ available: string; current: string } | null>(null);
  // Shortly after start: are there newer mods, and a newer signed build of the app? Nothing is downloaded until the person says so.
  // Asked again every few hours, as the window can stay open for days, and once the server answers when it did not at first.
  useEffect(() => {
    let told: string | null = null; // the build already offered: putting it off holds until there is another one
    return keepLooking(async () => {
      const r = await backend.updates.check();
      store.setState(updatesFound(r));
      if (r.app.available && r.app.available !== told) { told = r.app.available; setAppUpdate({ available: r.app.available, current: r.app.current }); }
    }, 6000);
  }, [backend, store]);
  // The signed index of reviewed releases: when it could not be refreshed for its whole lifetime, installs and updates pause.
  // When the list was fetched lately and is still too old, HorizonMods did not renew it: that is not the player's connection.
  const [indexExpired, setIndexExpired] = useState<false | "ours" | "offline">(false);
  const seeIndex = useCallback((s: IndexStatus) => {
    const lately = !!s.fetchedAt && Date.now() - Date.parse(s.fetchedAt) < 24 * 3600_000;
    setIndexExpired(s.state !== "expired" ? false : lately ? "ours" : "offline");
  }, []);
  useEffect(() => {
    const look = () => void backend.updates.indexStatus().then(seeIndex, () => undefined);
    const t = setTimeout(look, 3000);
    const every = window.setInterval(look, 10 * 60_000); // it can also expire while the app is open
    const off = backend.on("library", look);
    return () => { clearTimeout(t); window.clearInterval(every); off(); };
  }, [backend, seeIndex]);
  const [portUpdates, setPortUpdates] = useState<PortUpdate[]>([]);
  // have the ports the person follows changed? (a few seconds in, so start-up is not slowed) One that was put off is not offered again
  useEffect(() => {
    const told = new Set<string>();
    return keepLooking(async () => {
      const found = (await backend.ports.check()).filter((p) => !told.has(p.url));
      found.forEach((p) => told.add(p.url));
      if (found.length) setPortUpdates((open) => [...open, ...found]);
    }, 4000);
  }, [backend]);
  // the setup asked for a port choice: show it once; Home and Settings can open it again
  useEffect(() => {
    void backend.system.loaderWanted().then((w) => w && setLoaders(true), () => undefined);
    const open = () => setLoaders(true);
    window.addEventListener(PORTS_EVENT, open);
    return () => window.removeEventListener(PORTS_EVENT, open);
  }, [backend]);
  const act = useApp((s) => s.act);
  const installFile = useApp((s) => s.installFile);
  const toast = useApp((s) => s.toast);
  const refresh = useApp((s) => s.refresh);
  const [dragging, setDragging] = useState(false);
  // Dropping .hzpack files on the window installs them (desktop only; the browser preview has no file paths).
  useEffect(() => {
    if (!IS_DESKTOP) return;
    let off: (() => void) | undefined;
    let dead = false;
    void getCurrentWebview().onDragDropEvent((e) => {
      const p = e.payload;
      // a saves drop zone on the screen shows its own highlight
      if (p.type === "over") setDragging(!document.querySelector("[data-save-drop]"));
      else if (p.type === "drop") {
        setDragging(false);
        void (async () => {
          const packs = hzpackPaths(p.paths);
          // a saves drop zone on the screen takes anything that is not a mod
          if (!packs.length && document.querySelector("[data-save-drop]")) return;
          if (packs.length < p.paths.length) toast("error", "Only .hzpack files can be installed here. If you downloaded a .zip, look inside it for a .hzpack; a mod made for another tool cannot be installed.");
          for (const f of packs) await installFile(f);
          await refresh();
        })();
      } else setDragging(false);
    }).then((u) => { if (dead) u(); else off = u; });
    return () => { dead = true; off?.(); };
  }, [backend, installFile, refresh, toast]);
  const { pathname } = useLocation();
  const scroller = useRef<HTMLElement>(null);
  // every page starts at its top, not where the last one was scrolled to
  useLayoutEffect(() => { if (scroller.current) scroller.current.scrollTop = 0; }, [pathname]);
  const mods = useApp((s) => s.mods);
  const transfers = useApp((s) => s.transfers);
  const loadouts = useApp((s) => s.loadouts);
  const account = useApp((s) => s.account);
  const online = useApp((s) => s.online);
  const toasts = useApp((s) => s.toasts);
  const dismiss = useApp((s) => s.dismissToast);
  const paletteOpen = useApp((s) => s.paletteOpen);
  const clashes = useOpenClashes();
  const flagged = new Set(clashes.flatMap((c) => c.idents));
  // the same things Home asks you to check
  const needsLook = (m: (typeof mods)[number]) => flagged.has(m.ident) || m.damaged || m.codeChanged || m.compat === "needs-update" || m.compat === "incompatible" || lacks(m, mods).length > 0;
  // how tall the messages at the bottom are right now, so windows over the app end above them
  const [toastRow, setToastRow] = useState<HTMLDivElement | null>(null);
  useEffect(() => {
    if (!toastRow || typeof ResizeObserver === "undefined") return;
    const root = document.documentElement.style;
    const watch = new ResizeObserver(() => root.setProperty("--toasts-h", `${toastRow.offsetHeight}px`));
    watch.observe(toastRow);
    return () => { watch.disconnect(); root.removeProperty("--toasts-h"); };
  }, [toastRow]);
  const launchGame = useApp((s) => s.launchGame);
  const running = useApp((s) => s.game?.running ?? false);
  const select = useApp((s) => s.select);
  const setPalette = useApp((s) => s.setPalette);
  const game = useApp((s) => s.game);
  const active = game?.installs.find((i) => i.id === game.activeId);
  const navigate = useNavigate();
  // A horizon:// link opened the app (for example the end of a repository proof in the browser).
  useEffect(() => {
    const go = (l: { kind: string; ident?: string; code?: string }) => {
      if (l.kind === "workshop") navigate("/workshop");
      // an install link only opens the mod page: installing is the person's own click there
      else if ((l.kind === "mod" || l.kind === "install") && l.ident) navigate(`/discover?mod=${l.ident}`);
      else if (l.kind === "bundle" && l.code) navigate(`/bundle/${l.code}`); // the same: it only opens the page
    };
    const off = backend.on("deeplink", go);
    // the link that started the app arrived before this page was listening
    void backend.system.pendingLink().then((l) => l && go(l), () => undefined);
    return off;
  }, [backend, navigate]);
  // A message's "Show" button: the mod's panel is in the Garage, wherever the person is now.
  const reveal = useApp((s) => s.reveal);
  const show = useApp((s) => s.show);
  useEffect(() => {
    if (reveal === null) return;
    navigate("/garage");
    show(null);
  }, [reveal, navigate, show]);
  // Messages the launcher left (a revoked mod switched off, an interrupted launch rolled back): each shown once, and they
  // stay until closed. Looked up at start, on focus, every 30 s, whenever a launch starts or ends, and when the account changes.
  const phase = useApp((s) => s.launch.phase);
  const noticesBusy = useRef(false);
  useEffect(() => {
    const show = () => {
      if (noticesBusy.current) return;
      noticesBusy.current = true;
      backend.system.notices()
        .then((list) => {
          for (const n of list) toast(n.kind === "revoked" || n.kind === "account" ? "error" : "info", n.body, true);
          if (list.length === 0) return undefined;
          void refresh(); // a notice often means mods changed in the background (switched off)
          return backend.system.noticesRead(list.map((n) => n.id));
        })
        .catch(() => undefined)
        .finally(() => { noticesBusy.current = false; });
    };
    show();
    const id = window.setInterval(show, 30_000);
    window.addEventListener("focus", show);
    const off = backend.on("account", show);
    return () => { off(); window.clearInterval(id); window.removeEventListener("focus", show); };
  }, [backend, toast, refresh, phase]);
  const [q, setQ] = useState("");
  const live = transfers.filter((t) => t.state !== "done" && t.state !== "cancelled" && t.state !== "failed");
  const total = live.reduce((a, t) => a + t.bytesTotal, 0);
  const done = live.reduce((a, t) => a + t.bytesDone, 0);
  const pct = total ? Math.round((done / total) * 100) : 0;
  const joined = useChanged(live.length, (was, now) => now > was);
  const counts: Record<string, number> = { "/loadouts": loadouts.length, "/transfers": live.length, "/updates": useApp((s) => s.updatesReady) ?? 0 };
  // the window and screen readers name the page, not only the app
  const page = PAGE_TITLE.find(([p]) => pathname === p || pathname.startsWith(`${p}/`))?.[1] ?? "Home";
  useEffect(() => { document.title = `${page} · HorizonMods`; }, [page]);
  const wide = WIDE.some((p) => pathname.startsWith(p)) || pathname.startsWith("/sign-in");
  const shown = mods.filter((m) => m.title.toLowerCase().includes(q.trim().toLowerCase()));

  const member = account.kind === "member" ? account.handle : null;
  const setAge = useApp((s) => s.setAge);
  useEffect(() => {
    if (!member) { setAge(null); return; }
    backend.account.age().then(setAge, () => {}); // offline: asked again the next time
  }, [member, backend, setAge]);
  const items: { to: string; label: string }[] = [...TABS];

  // The bright underline slides to the active tab instead of jumping.
  const tabs = useRef<HTMLElement>(null);
  useLayoutEffect(() => {
    const nav = tabs.current;
    if (!nav) return;
    const place = () => {
      const on = nav.querySelector<HTMLElement>(".tab.active");
      nav.style.setProperty("--ink-x", `${on?.offsetLeft ?? 0}px`);
      nav.style.setProperty("--ink-w", `${on?.offsetWidth ?? 0}px`);
      nav.classList.toggle("ink-off", !on);
    };
    place();
    window.addEventListener("resize", place);
    void document.fonts?.ready.then(place);
    return () => window.removeEventListener("resize", place);
  }, [pathname, items.length]);

  return (
    <div className="shell">
      {portUpdates.length > 0 && <PortUpdates updates={portUpdates} onClose={() => setPortUpdates([])} />}
      <PasskeyAsk />
      <CodeAsk />
      <InstallAsk />
      {loaders && <GamePortsModal onClose={() => setLoaders(false)} />}
      {tour && <Tour onClose={() => { globalThis.localStorage?.setItem(TOUR_KEY, "1"); setTour(false); }} />}
      <a className="skip" href="#main">Skip to content</a>
      <header className="topbar" data-tauri-drag-region>
        <div className="brand" data-tauri-drag-region>
          <span>Horizon<b>Mods</b></span>
        </div>
        <div className="history">
          <button type="button" className="icon-btn" aria-label="Back" title="Back (Alt+Left)" onClick={() => navigate(-1)}>‹</button>
          <button type="button" className="icon-btn" aria-label="Forward" title="Forward (Alt+Right)" onClick={() => navigate(1)}>›</button>
        </div>
        <nav aria-label="Main" className="tabs" ref={tabs}>
          {items.map((n) => <NavLink key={n.to} to={n.to} end={n.to === "/"} className="tab" aria-label={n.label}>{n.label}</NavLink>)}
          <span className="tab-ink" aria-hidden="true" />
        </nav>
        <div className="grow" data-tauri-drag-region />
        {member && <NotesBell />}
        <NavLink to="/settings" className="icon-btn" aria-label="Settings" title="Settings (Ctrl+,)"><Icon name="settings" size={18} /></NavLink>
        <NavLink to="/sign-in" className="avatar" aria-label={account.kind === "guest" ? "Guest, sign in" : `Signed in as ${account.handle}`} title={account.kind === "guest" ? "Guest · everything works offline" : account.handle}>
          {account.kind === "guest" ? "G" : account.handle.slice(0, 1).toUpperCase()}
        </NavLink>
        {IS_DESKTOP && <WindowControls />}
      </header>
      <div className="body">
        {!wide && (
          <aside className="side" aria-label="Library">
            <input className="input side-search" type="search" placeholder="Search your mods" aria-label="Search your mods" value={q} onChange={(e) => setQ(e.target.value)} />
            <NavLink to="/" end className="game-entry">
              <GameIcon src={active?.icon} />
              <span><strong>Game</strong><span className="muted small">{running ? "Running" : active ? "Ready" : "Not detected"}</span></span>
            </NavLink>
            <NavLink to="/settings" className="side-link side-add">+ Add or change game</NavLink>
            <h2 className="side-h">Tools</h2>
            {TOOLS.map((n) => (
              <NavLink key={n.to} to={n.to} className="side-link">
                <span>{n.label}</span><Count n={counts[n.to] ?? 0} />
              </NavLink>
            ))}
            <h2 className="side-h">Mods ({mods.length})</h2>
            <ul className="side-mods">
              {shown.map((m) => (
                <li key={m.ident}>
                  <button type="button" className="side-link" onClick={() => { select(m.ident); navigate("/garage"); }}>
                    <span className={!m.enabled ? "dot" : needsLook(m) ? "dot dot-warn" : "dot dot-on"} aria-hidden="true" /><span className="side-title">{m.title}</span>
                    {m.review === "unreviewed" && <span className="side-flag" title="Not a reviewed release">unreviewed</span>}
                    <span className="sr-only">{!m.enabled ? "off" : needsLook(m) ? "on, needs a look" : "on"}{m.review === "unreviewed" ? ", not a reviewed release" : ""}</span>
                  </button>
                </li>
              ))}
              {shown.length === 0 && <li className="muted small pad-s">{mods.length ? "No match" : "Nothing installed yet"}</li>}
            </ul>
          </aside>
        )}
        <div className="content">
          {appUpdate && (
            <div className="update-bar" role="status">
              <span>HorizonMods {appUpdate.available} is ready. You have {appUpdate.current}.</span>
              <UpdateApp />
              <button type="button" className="btn btn-s btn-ghost" onClick={() => setAppUpdate(null)}>Later</button>
            </div>
          )}
          {indexExpired && (
            <div className="update-bar" role="alert">
              <span>{indexExpired === "ours" ? "HorizonMods has not renewed its list of reviewed mods, so new installs and updates are paused. This is on our side, not your connection." : "The list of reviewed mods could not be refreshed for two weeks, so new installs and updates are paused."} Installed mods keep working.</span>
              <button type="button" className="btn btn-s btn-primary" onClick={() => void act(() => backend.updates.refreshIndex(), "Checked").then((s) => { if (s) seeIndex(s); })}>Try again</button>
            </div>
          )}
          {account.kind === "member" && account.suspended && <div role="alert" className="banner banner-warn">This account is suspended. You can still play and use your installed mods, but uploads, ratings, comments and follows are refused. Think this is a mistake? Sign out and sign in again: the page in your browser has a form to ask for another look.</div>}
          {!online && <div role="status" className="banner">You are offline. Library and Launch still work; Discover shows what it loaded earlier.</div>}
          <main id="main" ref={scroller} tabIndex={-1} className="main"><ErrorBoundary key={pathname}><Outlet /></ErrorBoundary></main>
        </div>
        <div id="panel-slot" className="panel-slot" />
      </div>
      <footer className="statusbar">
        <NavLink to="/discover" className="status-item">+ Add a mod</NavLink>
        <NavLink to="/transfers" className="status-item status-dl">
          <span>Downloads{live.length ? ` · ${live.length} active` : ""}</span>
          <span key={joined} className={`dl-bar${joined ? " pulse" : ""}`} aria-hidden="true"><i style={{ width: `${live.length ? pct : 0}%` }} /></span>
        </NavLink>
        <span className="status-item muted">{running ? "Game running" : "Game stopped"}</span>
      </footer>
      <div ref={setToastRow} className="toasts" role="region" aria-label="Notifications" aria-live="polite">
        {toasts.map((t) => <ToastItem key={t.id} t={t} onDismiss={() => dismiss(t.id)} />)}
      </div>
      {dragging && <div className="drop-overlay" role="status">Drop a .hzpack file to install it</div>}
      {paletteOpen && <Palette />}
    </div>
  );
}
