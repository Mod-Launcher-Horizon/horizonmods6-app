import { useEffect, useState } from "react";
import type { Backend } from "../ipc/contract";

// The banner is a few MB over IPC, so it is fetched once per install and kept until the app closes.
const cache = new Map<string, string | null>();

/** The game's banner (data URL) for the given install, or null while loading / when the folder has none. */
export function useGameHero(backend: Backend, installId: string | undefined): string | null {
  const [hero, setHero] = useState<string | null>(installId ? (cache.get(installId) ?? null) : null);
  useEffect(() => {
    if (!installId) { setHero(null); return; }
    if (cache.has(installId)) { setHero(cache.get(installId) ?? null); return; }
    let live = true;
    backend.game.hero().then((h) => { cache.set(installId, h); if (live) setHero(h); }, () => undefined);
    return () => { live = false; };
  }, [backend, installId]);
  return hero;
}
