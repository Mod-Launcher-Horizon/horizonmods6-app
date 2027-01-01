import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach, beforeEach } from "vitest";

// Node's own localStorage needs a file flag and is missing here, so give every test a working in-memory one.
// The first-run tours are modals that navigate; tests opt in to them explicitly.
// So a test must not empty the storage itself: on a slow machine a tour then starts half way through and takes the page elsewhere.
const store = new Map<string, string>();
Object.defineProperty(globalThis, "localStorage", {
  configurable: true,
  value: { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => void store.set(k, String(v)), removeItem: (k: string) => void store.delete(k), clear: () => store.clear() },
});
beforeEach(() => { store.clear(); store.set("hz.tour", "1"); store.set("hz.tour.workshop", "1"); });
afterEach(cleanup);
