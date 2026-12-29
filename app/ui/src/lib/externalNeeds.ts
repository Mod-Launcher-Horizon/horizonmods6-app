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

const TOLD = "hz.externalTold";

/** Of these, the ones neither had nor already pointed out; they count as pointed out from now. */
export function newToThem(needs: ExternalNeed[]): ExternalNeed[] {
  let told: string[] = [];
  try { const v = JSON.parse(globalThis.localStorage?.getItem(TOLD) ?? "[]") as unknown; if (Array.isArray(v)) told = v.filter((x): x is string => typeof x === "string"); } catch { /* said again */ }
  const have = readHave();
  const fresh = needs.filter((n) => !have.includes(externalKey(n)) && !told.includes(externalKey(n)));
  if (fresh.length > 0) markTold(fresh);
  return fresh;
}

/** Said already (in the install question), so the library does not say it again. */
export function markTold(needs: ExternalNeed[]) {
  let told: string[] = [];
  try { const v = JSON.parse(globalThis.localStorage?.getItem(TOLD) ?? "[]") as unknown; if (Array.isArray(v)) told = v.filter((x): x is string => typeof x === "string"); } catch { /* starts over */ }
  try { globalThis.localStorage?.setItem(TOLD, JSON.stringify([...new Set([...told, ...needs.map(externalKey)])].slice(-500))); } catch { /* said again */ }
}
