import { useEffect } from "react";
import { NavLink, Outlet, useLocation, useNavigate } from "react-router";
import { useApp } from "../state/store";
import { Palette } from "./Palette";

const NAV = [
  { to: "/", label: "Home" },
  { to: "/discover", label: "Discover" },
  { to: "/garage", label: "Garage" },
  { to: "/sequence", label: "Sequence" },
  { to: "/loadouts", label: "Loadouts" },
  { to: "/transfers", label: "Transfers" },
  { to: "/updates", label: "Updates" },
  { to: "/workshop", label: "Workshop" },
  { to: "/settings", label: "Settings" },
] as const;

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
  const counts: Record<string, number> = {
    "/garage": mods.length, "/loadouts": loadouts.length, "/transfers": transfers.filter((t) => t.state !== "done" && t.state !== "cancelled").length,
  };

  return (
    <div className="shell">
      <a className="skip" href="#main">Skip to content</a>
      <nav aria-label="Main" className="nav">
        <div className="brand">
          <svg width="28" height="28" viewBox="0 0 28 28" aria-hidden="true"><circle cx="14" cy="16" r="9" fill="var(--hz-coral)" /><rect x="0" y="16" width="28" height="12" fill="var(--hz-side)" /><line x1="0" y1="16" x2="28" y2="16" stroke="var(--hz-teal)" strokeWidth="2" /></svg>
          <span>Horizon<b>Mods</b></span>
        </div>
        {NAV.map((n) => (
          <NavLink key={n.to} to={n.to} end={n.to === "/"} className="nav-link">
            <span>{n.label}</span>{counts[n.to] ? <span className="mono muted">{counts[n.to]}</span> : null}
          </NavLink>
        ))}
        <div className="grow" />
        {pathname !== "/" && <button type="button" className="btn btn-launch" disabled={running} onClick={() => void launchGame("modded")}>{LAUNCH_LABEL.modded}</button>}
        <NavLink to="/sign-in" className="account-chip">
          <span className="status-ok" aria-hidden="true">●</span>{" "}
          {account.kind === "guest" ? <>Guest<br />Everything works offline</> : <>Signed in as {account.handle}</>}
        </NavLink>
      </nav>
      <div className="content">
        {!online && <div role="status" className="banner">You are offline. Library and Launch still work; Discover shows cached results.</div>}
        <main id="main" tabIndex={-1} className="main"><Outlet /></main>
      </div>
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
