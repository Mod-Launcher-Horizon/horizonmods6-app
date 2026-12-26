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
