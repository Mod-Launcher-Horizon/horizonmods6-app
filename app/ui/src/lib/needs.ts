import type { LibraryMod } from "../ipc/contract";

/** What stops a switched-on mod from being launched: a needed mod that is off or not installed, or one in a version it does not accept. */
export function lacks(mod: LibraryMod, mods: LibraryMod[]): string[] {
  if (!mod.enabled) return [];
  const name = (ident: string) => mods.find((m) => m.ident === ident)?.title ?? ident;
  return [
    ...mod.needs.filter((n) => !mods.some((m) => m.ident === n && m.enabled)).map((n) => `${name(n)}, which is ${mods.some((m) => m.ident === n) ? "off" : "not installed"}`),
    ...(mod.needsOther ?? []).map((n) => `${name(n.ident)} in version ${n.range} (${n.have} is in use)`),
  ];
}

/** Everything a mod needs, and what those need: installed ones that are off (in the order to switch them on) and ones that are not installed. */
export function chainOf(ident: string, mods: LibraryMod[]): { off: LibraryMod[]; missing: string[] } {
  const off: LibraryMod[] = [], missing: string[] = [], seen = new Set([ident]);
  const visit = (id: string) => {
    for (const n of mods.find((m) => m.ident === id)?.needs ?? []) {
      if (seen.has(n)) continue;
      seen.add(n);
      const m = mods.find((x) => x.ident === n);
      if (!m) { missing.push(n); continue; }
      visit(n);
      if (!m.enabled) off.push(m);
    }
  };
  visit(ident);
  return { off, missing };
}

const KEY = "hz.code-ok";
const key = (m: LibraryMod) => `${m.ident}@${m.rev}`;
const said = (): string[] => { try { const v = JSON.parse(globalThis.localStorage?.getItem(KEY) ?? "[]") as unknown; return Array.isArray(v) ? v.map(String) : []; } catch { return []; } };
/** Mods with a program inside that no moderator reviewed and the person has not agreed to yet, in this version. */
export const unagreedCode = (mods: LibraryMod[]) => mods.filter((m) => m.nativeCode && m.review !== "reviewed" && !said().includes(key(m)));
export function agreeToCode(mods: LibraryMod[]) {
  try { globalThis.localStorage?.setItem(KEY, JSON.stringify([...new Set([...said(), ...mods.map(key)])].slice(-500))); } catch { /* it is asked again */ }
}
