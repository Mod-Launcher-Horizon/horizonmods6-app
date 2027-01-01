import type { LibraryMod } from "../ipc/contract";

export type Tone = "ok" | "warn" | "off" | "bad";

const compatLabel = { compatible: "Compatible", "needs-update": "Needs update", incompatible: "Incompatible", unknown: "Unknown build" } as const;

/** The server's reason codes for a revocation, in words. "withdrawn" is the creator's own and "other" says nothing. */
const REVOKED: Record<string, string> = { malware: "malware", stolen: "it uses someone else's work without permission", licence: "a licence problem", broken: "it breaks the game or other mods", other: "" };
export const revokedReason = (code: string) => REVOKED[code] ?? code;

export function modStatus(mod: LibraryMod, clashed: boolean, lacking = false): { label: string; tone: Tone } {
  if (mod.revoked) return { label: mod.revoked === "withdrawn" ? "Withdrawn" : "Revoked", tone: "bad" };
  if (!mod.enabled) return { label: "Off", tone: "off" };
  if (mod.compat === "incompatible") return { label: compatLabel.incompatible, tone: "bad" };
  if (lacking) return { label: "Needs another mod", tone: "warn" };
  // (after the reasons it would not run) a copy from a file or changed on disk, of a mod the reviewed list knows: the title and files are the copy's own
  if (mod.review === "unreviewed") return { label: "Unreviewed copy", tone: "warn" };
  if (clashed) return { label: "Conflict", tone: "warn" };
  if (mod.hostNote && mod.compat === "compatible") return { label: "Other setup", tone: "warn" };
  return { label: compatLabel[mod.compat], tone: mod.compat === "compatible" ? "ok" : "warn" };
}

// Deterministic cover art: a few dusk gradients picked by the ident, so cards stay recognisable.
const COVERS = [["#2b2070", "#ac8dff"], ["#4a2a9a", "#e3d9ff"], ["#241a60", "#7243f5"], ["#33207f", "#e9b25b"], ["#1e1750", "#e3d9ff"]] as const;
export function cover(ident: string): { sky: string; sun: string } {
  const h = [...ident].reduce((n, c) => (n * 31 + c.charCodeAt(0)) >>> 0, 7);
  const [sky, sun] = COVERS[h % COVERS.length] as readonly [string, string];
  return { sky, sun };
}

export function formatBytes(n: number): string {
  // a little under the full unit: "1.0 GB", never "1000.0 MB"
  if (n >= 999.95e6) return `${(n / 1e9).toFixed(1)} GB`;
  if (n >= 999.5e3) return `${(n / 1e6).toFixed(1)} MB`;
  return n <= 0 ? "0 kB" : `${Math.max(1, Math.round(n / 1e3))} kB`;
}

export function eta(done: number, total: number, perSec: number): string {
  if (perSec <= 0 || total <= done) return ""; // nothing came yet, or the size is not known
  const s = Math.ceil((total - done) / perSec);
  const min = Math.ceil(s / 60);
  return s < 60 ? `${s} s left` : min < 120 ? `${min} min left` : `${Math.round(min / 60)} h left`;
}

/** What a running download says under its bar: how fast, how long still, how much of it is here. What is not known is left out. */
export function progressText(t: { bytesDone: number; bytesTotal: number; bytesPerSec: number }, active: boolean): string {
  const speed = active && t.bytesPerSec > 0 ? [`${formatBytes(t.bytesPerSec)}/s`, eta(t.bytesDone, t.bytesTotal, t.bytesPerSec)] : [];
  return [...speed, t.bytesTotal > 0 ? `${formatBytes(t.bytesDone)} of ${formatBytes(t.bytesTotal)}` : t.bytesDone > 0 ? formatBytes(t.bytesDone) : ""].filter(Boolean).join(" · ");
}
