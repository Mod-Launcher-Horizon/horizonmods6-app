export const THEMES = [{ id: "black", label: "Black" }, { id: "og", label: "OG" }, { id: "midnight", label: "Midnight" }, { id: "dusk", label: "Dusk" }] as const;
export type Theme = (typeof THEMES)[number]["id"];

// shortcut: stored per machine in localStorage, not in the vault; move into Settings if it must roam with the account.
export function getTheme(): Theme {
  let t: string | null = null;
  try { t = localStorage.getItem("hz.theme"); } catch { /* storage blocked: fall back to the default */ }
  return THEMES.some((x) => x.id === t) ? (t as Theme) : "black";
}

/** `animate`: cross-fade the whole window to the new colours (View Transitions); falls back to an instant switch. */
export function applyTheme(t: Theme, animate = false): void {
  const set = () => { document.documentElement.dataset.theme = t; };
  const calm = typeof window !== "undefined" && window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
  if (animate && !calm && "startViewTransition" in document) (document as Document & { startViewTransition(cb: () => void): unknown }).startViewTransition(set);
  else set();
  try { localStorage.setItem("hz.theme", t); } catch { /* storage blocked: the theme just will not persist */ }
}

/** How large everything is drawn, in percent. The whole window is zoomed, so no screen has to know about it. */
// 115 is the most at which the window buttons still fit in the smallest window (960 wide)
export const SIZES = [100, 108, 115] as const;
export function getTextSize(): number {
  let n = 100;
  try { n = Number(localStorage.getItem("hz.textsize") ?? 100); } catch { /* storage blocked */ }
  return (SIZES as readonly number[]).includes(n) ? n : 100;
}
export function applyTextSize(n: number): void {
  try { localStorage.setItem("hz.textsize", String(n)); } catch { /* storage blocked: the size just will not persist */ }
  // outside the app (tests, a browser) there is no window to zoom
  if ("__TAURI_INTERNALS__" in window) void import("@tauri-apps/api/webview").then((w) => w.getCurrentWebview().setZoom(n / 100)).catch(() => undefined);
}
