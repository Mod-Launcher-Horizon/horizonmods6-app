import { useMemo } from "react";
import type { Clash } from "../ipc/contract";
import { useApp } from "../state/store";

/** Kept on this computer: only which warnings to stop repeating, nothing the launch depends on. */
const KEY = "hz.settled";
/** Two mods writing the same files with this winner. Another order, or another mod joining in, is a new question. */
const keyOf = (c: Clash) => `${c.winner}>${c.idents.filter((i) => i !== c.winner).sort().join(",")}`;

export function readSettled(): string[] {
  try {
    const v = JSON.parse(globalThis.localStorage?.getItem(KEY) ?? "[]") as unknown;
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];
  } catch { return []; }
}
export function writeSettled(keys: string[]) {
  try { globalThis.localStorage?.setItem(KEY, JSON.stringify(keys.slice(-500))); } catch { /* the warning only comes back */ }
}

/** Only file clashes can be settled: they have a winner. A declared conflict or an order loop still needs a change. */
export const isSettled = (c: Clash, settled: string[]) => c.kind === "file" && !!c.winner && settled.includes(keyOf(c));
export const settle = (c: Clash, settled: string[], on: boolean) => (on ? [...new Set([...settled, keyOf(c)])] : settled.filter((k) => k !== keyOf(c)));

/** The clashes that still need a decision. */
export function useOpenClashes(): Clash[] {
  const clashes = useApp((s) => s.sequence.clashes);
  const settled = useApp((s) => s.settled);
  return useMemo(() => clashes.filter((c) => !isSettled(c, settled)), [clashes, settled]);
}
