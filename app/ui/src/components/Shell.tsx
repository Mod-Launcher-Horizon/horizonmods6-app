import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { NavLink, Outlet, useLocation, useNavigate } from "react-router";
import { useApp } from "../state/store";
import { GameIcon } from "./ui";
import { Palette } from "./Palette";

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
// Store-like pages use the full width; library-like pages get the left list.
const WIDE = ["/discover", "/workshop"];

// Only the desktop shell has a window to drive; the browser preview shows no controls.
const IS_DESKTOP = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

function WindowControls() {
  const w = getCurrentWindow();
  return (
    <div className="win-controls">
      <button type="button" className="win-btn" aria-label="Minimize" onClick={() => void w.minimize()}><svg width="10" height="10" viewBox="0 0 10 10"><path d="M0 5h10" stroke="currentColor" /></svg></button>
      <button type="button" className="win-btn" aria-label="Maximize or restore" onClick={() => void w.toggleMaximize()}><svg width="10" height="10" viewBox="0 0 10 10"><rect x=".5" y=".5" width="9" height="9" fill="none" stroke="currentColor" /></svg></button>
      <button type="button" className="win-btn win-close" aria-label="Close" onClick={() => void w.close()}><svg width="10" height="10" viewBox="0 0 10 10"><path d="M0 0l10 10M10 0L0 10" stroke="currentColor" /></svg></button>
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

export function Shell() {
  useShortcuts();
  const { pathname } = useLocation();
  const mods = useApp((s) => s.mods);
  const transfers = useApp((s) => s.transfers);
  const loadouts = useApp((s) => s.loadouts);
  const account = useApp((s) => s.account);
  const online = useApp((s) => s.online);
  const toasts = useApp((s) => s.toasts);
  const dismiss = useApp((s) => s.dismissToast);
  const paletteOpen = useApp((s) => s.paletteOpen);
  const launchGame = useApp((s) => s.launchGame);
  const running = useApp((s) => s.game?.running ?? false);
  const select = useApp((s) => s.select);
  const setPalette = useApp((s) => s.setPalette);
  const game = useApp((s) => s.game);
  const active = game?.installs.find((i) => i.id === game.activeId);
  const navigate = useNavigate();
  const [q, setQ] = useState("");
  const live = transfers.filter((t) => t.state !== "done" && t.state !== "cancelled" && t.state !== "failed");
  const total = live.reduce((a, t) => a + t.bytesTotal, 0);
  const done = live.reduce((a, t) => a + t.bytesDone, 0);
  const pct = total ? Math.round((done / total) * 100) : 0;
  const counts: Record<string, number> = { "/loadouts": loadouts.length, "/transfers": live.length };
  const wide = WIDE.some((p) => pathname.startsWith(p)) || pathname.startsWith("/sign-in") || pathname.startsWith("/settings");
  const shown = mods.filter((m) => m.title.toLowerCase().includes(q.trim().toLowerCase()));

  return (
    <div className="shell">
      <a className="skip" href="#main">Skip to content</a>
      <header className="topbar" data-tauri-drag-region>
        <div className="brand" data-tauri-drag-region>
          <img src="/logo.png" width="30" height="30" alt="" />
          <span>Horizon<b>Mods</b></span>
        </div>
        <div className="history">
          <button type="button" className="icon-btn" aria-label="Back" onClick={() => navigate(-1)}>‹</button>
          <button type="button" className="icon-btn" aria-label="Forward" onClick={() => navigate(1)}>›</button>
        </div>
        <nav aria-label="Main" className="tabs">
          {TABS.map((n) => <NavLink key={n.to} to={n.to} end={n.to === "/"} className="tab">{n.label}</NavLink>)}
        </nav>
        <div className="grow" data-tauri-drag-region />
        {pathname !== "/" && <button type="button" className="btn btn-launch btn-s" disabled={running} onClick={() => void launchGame("modded")}>{LAUNCH_LABEL.modded}</button>}
        <button type="button" className="search-pill" aria-label="Search" onClick={() => setPalette(true)}><span aria-hidden="true">⌕</span><span className="search-label">Search</span> <kbd>Ctrl K</kbd></button>
        <NavLink to="/settings" className="icon-btn" aria-label="Settings">⚙</NavLink>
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
              <span><strong>GTA VI</strong><span className="muted small">{running ? "Running" : "Ready"}</span></span>
            </NavLink>
            <NavLink to="/settings" className="side-link side-add">+ Add or change game</NavLink>
            <h2 className="side-h">Tools</h2>
            {TOOLS.map((n) => (
              <NavLink key={n.to} to={n.to} className="side-link">
                <span>{n.label}</span>{counts[n.to] ? <span className="mono muted">{counts[n.to]}</span> : null}
              </NavLink>
            ))}
            <h2 className="side-h">Mods ({mods.length})</h2>
            <ul className="side-mods">
              {shown.map((m) => (
                <li key={m.ident}>
                  <button type="button" className="side-link" onClick={() => { select(m.ident); navigate("/garage"); }}>
                    <span className={m.enabled ? "dot dot-on" : "dot"} aria-hidden="true" /><span className="side-title">{m.title}</span>
                    <span className="sr-only">{m.enabled ? "on" : "off"}</span>
                  </button>
                </li>
              ))}
              {shown.length === 0 && <li className="muted small pad-s">{mods.length ? "No match" : "Nothing installed yet"}</li>}
            </ul>
          </aside>
        )}
        <div className="content">
          {!online && <div role="status" className="banner">You are offline. Library and Launch still work; Discover shows cached results.</div>}
          <main id="main" tabIndex={-1} className="main"><Outlet /></main>
        </div>
      </div>
      <footer className="statusbar">
        <NavLink to="/discover" className="status-item">+ Add a mod</NavLink>
        <NavLink to="/transfers" className="status-item status-dl">
          <span>Downloads{live.length ? ` · ${live.length} active` : ""}</span>
          <span className="dl-bar" aria-hidden="true"><i style={{ width: `${live.length ? pct : 0}%` }} /></span>
        </NavLink>
        <span className="status-item muted">{running ? "Game running" : "Game stopped"} · Atlas {game?.atlas ?? "unknown"}</span>
      </footer>
      <div className="toasts" role="region" aria-label="Notifications" aria-live="polite">
        {toasts.map((t) => (
          <div key={t.id} className={`toast toast-${t.kind}`}>
            <span>{t.text}</span><button type="button" className="btn btn-ghost" onClick={() => dismiss(t.id)} aria-label="Dismiss notification">Dismiss</button>
          </div>
        ))}
      </div>
      {paletteOpen && <Palette />}
    </div>
  );
}
