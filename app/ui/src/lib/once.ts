import { useRef, useState } from "react";

/**
 * One call at a time: a second click or Ctrl+Enter while the first is on its way does nothing. `key` tells things apart that may
 * run side by side, such as the rows of a list. The first value is true while anything runs.
 */
export function useOnce(): [boolean, <T>(run: () => Promise<T>, key?: string) => Promise<T | undefined>] {
  const on = useRef(new Set<string>());
  const [busy, setBusy] = useState(false);
  return [busy, async (run, key = "") => {
    if (on.current.has(key)) return undefined;
    on.current.add(key);
    setBusy(true);
    try { return await run(); } finally { on.current.delete(key); setBusy(on.current.size > 0); }
  }];
}
