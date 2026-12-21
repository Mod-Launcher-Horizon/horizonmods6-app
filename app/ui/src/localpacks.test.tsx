import { describe, expect, it } from "vitest";
import { modStatus } from "./lib/status";
import type { LibraryMod } from "./ipc/contract";

const mod = (over: Partial<LibraryMod>): LibraryMod => ({
  ident: "ann/one", owner: "ann", title: "One", topic: "Visual", rev: "1.0.0", enabled: true, compat: "compatible", ...over,
} as LibraryMod);

describe("an unreviewed copy of a mod (issue 58)", () => {
  it("is labelled, after the reasons it could not run", () => {
    expect(modStatus(mod({ review: "unreviewed" }), false)).toEqual({ label: "Unreviewed copy", tone: "warn" });
    expect(modStatus(mod({ review: "reviewed" }), false).label).not.toBe("Unreviewed copy");
    expect(modStatus(mod({ review: "unreviewed", compat: "incompatible" }), false).tone).toBe("bad");
    expect(modStatus(mod({ review: "unreviewed", enabled: false }), false).label).toBe("Off");
  });
});
