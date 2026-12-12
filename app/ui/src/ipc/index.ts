import type { Backend } from "./contract";
import { MockBackend } from "./mock";
import { tauriBackend } from "./tauri";

export const insideTauri = () => typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export const createBackend = (): Backend => (insideTauri() ? tauriBackend : new MockBackend({ simulate: true }));
export type * from "./contract";
