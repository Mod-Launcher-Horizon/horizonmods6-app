import type { LibraryMod } from "../ipc/contract";

export type Tone = "ok" | "warn" | "off" | "bad";

const compatLabel = { compatible: "Compatible", "needs-update": "Needs update", incompatible: "Incompatible", unknown: "Unknown build" } as const;

export function modStatus(mod: LibraryMod, clashed: boolean): { label: string; tone: Tone } {
  if (!mod.enabled) return { label: "Off", tone: "off" };
  if (mod.compat === "incompatible") return { label: compatLabel.incompatible, tone: "bad" };
  if (clashed) return { label: "Clash", tone: "warn" };
  return { label: compatLabel[mod.compat], tone: mod.compat === "compatible" ? "ok" : "warn" };
}

// Deterministic cover art: a few dusk gradients picked by the ident, so cards stay recognisable.
const COVERS = [["#154550", "#2fd6be"], ["#8a4636", "#f3d9b1"], ["#1e5c66", "#2fd6be"], ["#17505a", "#e9b25b"], ["#123c47", "#f3d9b1"]] as const;
export function cover(ident: string): { sky: string; sun: string } {
  const h = [...ident].reduce((n, c) => (n * 31 + c.charCodeAt(0)) >>> 0, 7);
  const [sky, sun] = COVERS[h % COVERS.length] as readonly [string, string];
  return { sky, sun };
}

export function formatBytes(n: number): string {
  if (n >= 1e9) return `${(n / 1e9).toFixed(1)} GB`;
  if (n >= 1e6) return `${(n / 1e6).toFixed(1)} MB`;
  return `${Math.max(1, Math.round(n / 1e3))} kB`;
}

export function eta(done: number, total: number, perSec: number): string {
  if (perSec <= 0) return "";
  const s = Math.ceil((total - done) / perSec);
  return s >= 60 ? `${Math.ceil(s / 60)} min left` : `${s} s left`;
}
