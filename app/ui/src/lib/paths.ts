import { useApp } from "../state/store";

/** Streamer mode: whether paths are hidden, and a path as it may be shown. A path often holds the person's own name. */
export function useHidden(): [boolean, (path: string) => string] {
  const hide = useApp((s) => s.settings?.streamerMode ?? false);
  return [hide, (path) => (hide ? "hidden in streamer mode" : path)];
}
