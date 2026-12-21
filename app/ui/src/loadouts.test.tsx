import { describe, expect, it } from "vitest";
import { importNotes } from "./screens/Loadouts";

const base = { id: "1", name: "Shared", active: false, enabledCount: 1, updatedAt: "2027-01-15T00:00:00Z" };

describe("importing a loadout", () => {
  it("says nothing more when everything it turns on is installed", () => {
    expect(importNotes({ ...base, missing: [], revokedPins: [] })).toEqual([]);
  });

  it("names the mods that aren't installed (issue 61)", () => {
    const [note] = importNotes({ ...base, missing: ["ann/ghost"] });
    expect(note).toContain("1 mod isn't installed");
    expect(note).toContain("ann/ghost");
  });

  it("says when a pinned version was revoked and dropped (issue 62)", () => {
    const notes = importNotes({ ...base, missing: ["a/b", "c/d"], droppedPins: ["ann/one 1.3.0 (malware)"] });
    expect(notes).toHaveLength(2);
    expect(notes[0]).toContain("2 mods aren't installed");
    expect(notes[1]).toContain("revoked");
    expect(notes[1]).toContain("ann/one 1.3.0 (malware)");
  });
});
