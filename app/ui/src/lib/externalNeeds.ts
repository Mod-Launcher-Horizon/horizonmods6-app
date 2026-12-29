import type { ModDetail } from "@horizon/contracts";

/** Something a mod needs that HorizonMods does not offer, e.g. a script extender. */
export type ExternalNeed = NonNullable<ModDetail["externalNeeds"]>[number];

const KEY = "hz.externalHave";

/** One requirement: the same address for another version is another thing. */
export const externalKey = (n: ExternalNeed) => [n.url, n.name, n.version ?? ""].join("\n");

/** What the person said they already have, so they are not asked about them again. HorizonMods cannot check this. */
export function readHave(): string[] {
  try {
    const v = JSON.parse(globalThis.localStorage?.getItem(KEY) ?? "[]") as unknown;
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

export function setHave(need: ExternalNeed, have: boolean) {
  const key = externalKey(need), rest = readHave().filter((k) => k !== key);
  try { globalThis.localStorage?.setItem(KEY, JSON.stringify((have ? [...rest, key] : rest).slice(-500))); } catch { /* asked again next time */ }
}
