import type { ModDetail } from "@horizon/contracts";

/** Something a mod needs that HorizonMods does not offer, e.g. a script extender. */
export type ExternalNeed = NonNullable<ModDetail["externalNeeds"]>[number];

const KEY = "hz.externalHave";

/** The links the person said they already have, so they are not asked about them again. HorizonMods cannot check this. */
export function readHave(): string[] {
  try {
    const v = JSON.parse(globalThis.localStorage?.getItem(KEY) ?? "[]") as unknown;
    return Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];
  } catch {
    return [];
  }
}

export function setHave(url: string, have: boolean) {
  const rest = readHave().filter((u) => u !== url);
  try { globalThis.localStorage?.setItem(KEY, JSON.stringify((have ? [...rest, url] : rest).slice(-500))); } catch { /* asked again next time */ }
}
