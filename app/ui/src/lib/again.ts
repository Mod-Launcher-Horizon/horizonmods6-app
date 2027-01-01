import { useEffect, useRef } from "react";
import { useApp } from "../state/store";

/** Runs `ask` when the person presses F5 or Ctrl+R: for what a screen asked for itself, which `refresh` knows nothing of. */
export function useAgain(ask: () => void) {
  const n = useApp((s) => s.again);
  const seen = useRef(n);
  const latest = useRef(ask);
  latest.current = ask;
  useEffect(() => { if (seen.current !== n) { seen.current = n; latest.current(); } }, [n]);
}
