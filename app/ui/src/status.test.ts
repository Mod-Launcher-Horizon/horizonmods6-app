import { describe, expect, it } from "vitest";
import type { LibraryMod } from "./ipc/contract";
import { MockBackend } from "./ipc/mock";
import { modStatus } from "./lib/status";

describe("mod status on other hardware", () => {
  it("warns, and only while the mod is on and otherwise compatible", async () => {
    const [m] = (await new MockBackend({ simulate: false }).library.list()) as [LibraryMod];
    const note = { ...m, enabled: true, compat: "compatible" as const, hostNote: "made for NVIDIA graphics cards, this PC has AMD" };
    expect(modStatus(note, false)).toEqual({ label: "Other setup", tone: "warn" });
    expect(modStatus({ ...note, enabled: false }, false).label).toBe("Off");
    expect(modStatus({ ...note, compat: "incompatible" }, false).label).toBe("Incompatible");
    expect(modStatus({ ...note, hostNote: null }, false).label).toBe("Compatible");
  });

  it("says Revoked for a revoked mod, on or off", async () => {
    const [m] = (await new MockBackend({ simulate: false }).library.list()) as [LibraryMod];
    expect(modStatus({ ...m, enabled: false, revoked: "malware" }, false)).toEqual({ label: "Revoked", tone: "bad" });
    expect(modStatus({ ...m, enabled: true, revoked: "malware" }, false).label).toBe("Revoked");
  });
});
