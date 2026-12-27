import { lacks } from "./needs";
import type { Clash, LibraryMod } from "../ipc/contract";
import { modStatus } from "./status";

export function moveItem<T>(list: readonly T[], from: number, to: number): T[] {
  if (from === to || from < 0 || to < 0 || from >= list.length || to >= list.length) return [...list];
  const next = [...list];
  const [item] = next.splice(from, 1);
  next.splice(to, 0, item as T);
  return next;
}

/** Moves one row to where another is while locked rows keep their slots: they are stepped over. Unchanged when there is no free slot that way. */
export function moveFree(order: readonly string[], locked: readonly string[], from: number, to: number): string[] {
  const free = order.filter((id) => !locked.includes(id));
  const step = to > from ? 1 : -1;
  let at = to;
  while (at >= 0 && at < order.length && at !== from && locked.includes(order[at] as string)) at += step;
  const queue = moveItem(free, free.indexOf(order[from] as string), free.indexOf(order[at] as string));
  return order.map((id) => (locked.includes(id) ? id : (queue.shift() as string)));
}

/** Kahn's algorithm, stable on the current order. Returns the idents stuck in a cycle, if any. */
function topoSort(order: string[], byIdent: Map<string, LibraryMod>): { order: string[]; cycle: string[] } {
  const inSet = new Set(order);
  const before = new Map<string, Set<string>>(); // ident -> idents that must come first
  for (const id of order) {
    const m = byIdent.get(id);
    before.set(id, new Set([...(m?.needs ?? []), ...(m?.loadAfter ?? [])].filter((d) => inSet.has(d) && d !== id)));
  }
  const out: string[] = [];
  const left = [...order];
  while (left.length) {
    const i = left.findIndex((id) => [...(before.get(id) ?? [])].every((d) => out.includes(d)));
    if (i < 0) return { order: [...out, ...left], cycle: left };
    out.push(left.splice(i, 1)[0] as string);
  }
  return { order: out, cycle: [] };
}

/** Locked entries keep their slot; shortcut: edges that touch a locked entry are ignored. */
export function autoSort(order: string[], locked: string[], mods: LibraryMod[]): { order: string[]; cycle: string[] } {
  const byIdent = new Map(mods.map((m) => [m.ident, m]));
  const free = order.filter((id) => !locked.includes(id));
  const sorted = topoSort(free, byIdent);
  const queue = [...sorted.order];
  return { order: order.map((id) => (locked.includes(id) ? id : (queue.shift() as string))), cycle: sorted.cycle };
}

const name = (mods: Map<string, LibraryMod>, id: string) => mods.get(id)?.title ?? id;

/** Explains every problem among enabled mods in sequence order. */
export function computeClashes(order: string[], mods: LibraryMod[]): Clash[] {
  const byIdent = new Map(mods.map((m) => [m.ident, m]));
  const active = order.filter((id) => byIdent.get(id)?.enabled);
  const clashes: Clash[] = [];
  const seen = new Set<string>();
  for (const [i, a] of active.entries()) {
    for (const b of active.slice(i + 1)) {
      const ma = byIdent.get(a) as LibraryMod;
      const mb = byIdent.get(b) as LibraryMod;
      const files = ma.files.filter((f) => mb.files.includes(f));
      const key = `${a}|${b}`;
      if (files.length && !seen.has(key)) {
        seen.add(key);
        clashes.push({
          kind: "file", idents: [a, b], files, winner: b,
          explanation: `${name(byIdent, a)} and ${name(byIdent, b)} both write ${files.length === 1 ? files[0] : `${files.length} files`}. ${name(byIdent, b)} loads later, so it wins.`,
        });
      }
      if (ma.clashes.includes(b) || mb.clashes.includes(a)) {
        clashes.push({ kind: "declared", idents: [a, b], files: [], winner: null, explanation: `${name(byIdent, a)} declares that it cannot run together with ${name(byIdent, b)}. Turn one of them off.` });
      }
    }
  }
  const { cycle } = topoSort(active, byIdent);
  if (cycle.length) {
    clashes.push({ kind: "cycle", idents: cycle, files: [], winner: null, explanation: `${cycle.map((c) => name(byIdent, c)).join(", ")} each have to load after another one in this group, so no order satisfies all of them.` });
  }
  return clashes;
}

export type Segment = "ok" | "clash" | "warn" | "off";

/** One segment per mod in sequence order for the "Your loadout" strip on Home. */
export function horizonSegments(order: string[], mods: LibraryMod[], clashes: Clash[]): Segment[] {
  const byIdent = new Map(mods.map((m) => [m.ident, m]));
  const flagged = new Set(clashes.flatMap((c) => c.idents));
  return order.map((id) => {
    const m = byIdent.get(id);
    if (!m?.enabled) return "off";
    if (flagged.has(id)) return "clash";
    return modStatus(m, false, lacks(m, mods).length > 0).tone === "ok" ? "ok" : "warn";
  });
}
