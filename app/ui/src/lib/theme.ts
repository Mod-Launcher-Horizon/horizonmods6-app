export const THEMES = [{ id: "violet", label: "Violet" }, { id: "midnight", label: "Midnight" }, { id: "dusk", label: "Dusk" }] as const;
export type Theme = (typeof THEMES)[number]["id"];

// shortcut: stored per machine in localStorage, not in the vault; move into Settings if it must roam with the account.
export function getTheme(): Theme {
  let t: string | null = null;
  try { t = localStorage.getItem("hz.theme"); } catch { /* storage blocked: fall back to the default */ }
  return THEMES.some((x) => x.id === t) ? (t as Theme) : "violet";
}

export function applyTheme(t: Theme): void {
  document.documentElement.dataset.theme = t;
  try { localStorage.setItem("hz.theme", t); } catch { /* storage blocked: the theme just will not persist */ }
}
