/**
 * What the launcher remembers on this computer, or only until it closes where the web view allows no storage: touching it there
 * throws, and a screen that does so while it is drawn leaves the window empty.
 */
const memory = new Map<string, string>();
const attempt = <T>(on: (s: Storage) => T, instead: () => T): T => {
  try { return on(window.localStorage); } catch { return instead(); }
};
export const disk = {
  getItem: (key: string) => attempt((s) => s.getItem(key), () => memory.get(key) ?? null),
  setItem: (key: string, value: string) => attempt((s) => s.setItem(key, value), () => void memory.set(key, value)),
};
