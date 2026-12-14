import { useEffect, useState, useSyncExternalStore } from "react";
import { useBackend } from "../state/store";

const TTL = 5 * 60_000;
const cache = new Map<string, { at: number; p: Promise<string | null> }>();
let rev = 0;
const subs = new Set<() => void>();

/** Forget the remembered first screenshot of a mod (or of all), after pictures were sent or approved. Open covers load again. */
export function forgetShots(ident?: string) {
  if (ident) cache.delete(ident); else cache.clear();
  rev++;
  subs.forEach((f) => f());
}

/** A real mod ident (`owner/name`); the app's own art uses `horizonmods/...` and has no screenshots. */
export const isModIdent = (ident: string) => /^[a-z0-9._-]+\/[a-z0-9._-]+$/i.test(ident) && !ident.startsWith("horizonmods/");

/** The first published screenshot of a mod for a small picture, or null (none, offline, 18+ without sign-in). One request per mod, remembered for a few minutes. */
export function useShot(ident: string, enabled = true): string | null {
  const backend = useBackend();
  const r = useSyncExternalStore((f) => { subs.add(f); return () => { subs.delete(f); }; }, () => rev);
  const [src, setSrc] = useState<string | null>(null);
  const on = enabled && isModIdent(ident);
  useEffect(() => {
    if (!on) { setSrc(null); return; }
    let live = true;
    let hit = cache.get(ident);
    if (!hit || Date.now() - hit.at > TTL) {
      hit = { at: Date.now(), p: backend.catalog.gallery(ident, 1).then((a) => a[0] ?? null, () => null) };
      cache.set(ident, hit);
    }
    void hit.p.then((v) => { if (live) setSrc(v); });
    return () => { live = false; };
  }, [backend, ident, on, r]);
  return on ? src : null;
}
