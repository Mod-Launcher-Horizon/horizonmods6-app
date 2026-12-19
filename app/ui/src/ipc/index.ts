import type { Backend } from "./contract";
import { MockBackend } from "./mock";
import { tauriBackend } from "./tauri";

export const insideTauri = () => typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** While the HorizonMods server is not reachable (nothing cached either), Discover shows sample mods so the screen can be judged. Installing still goes to the real server. */
const withSampleCatalog = (real: Backend): Backend => {
  const sample = new MockBackend();
  const orSample = <A extends unknown[], T>(f: (...a: A) => Promise<T>, s: (...a: A) => Promise<T>) => (...a: A) => f(...a).catch(() => s(...a));
  return {
    ...real,
    catalog: {
      ...real.catalog,
      discover: orSample(real.catalog.discover, () => sample.catalog.discover()),
      search: orSample(real.catalog.search, (q) => sample.catalog.search(q)),
      detail: orSample(real.catalog.detail, (i) => sample.catalog.detail(i)),
    },
  };
};

export const createBackend = (): Backend => (insideTauri() ? withSampleCatalog(tauriBackend) : new MockBackend({ simulate: true }));
export type * from "./contract";
