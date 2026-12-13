import { describe, expect, it } from "vitest";
import { ago, dayLabel, isLate } from "./time";

const now = Date.parse("2026-12-13T12:00:00Z");
describe("time", () => {
  it("says how long ago, from seconds to days", () => {
    expect(ago("2026-12-13T11:59:40Z", now)).toBe("just now");
    expect(ago("2026-12-13T11:55:00Z", now)).toBe("5 min ago");
    expect(ago("2026-12-13T09:00:00Z", now)).toBe("3 h ago");
    expect(ago("2026-12-12T10:00:00Z", now)).toBe("yesterday");
    expect(ago("2026-12-10T12:00:00Z", now)).toBe("3 days ago");
    expect(ago("nonsense", now)).toBe("");
  });
  it("flags waits over a day", () => {
    expect(isLate("2026-12-12T11:00:00Z", now)).toBe(true);
    expect(isLate("2026-12-13T01:00:00Z", now)).toBe(false);
  });
  it("labels days for the timeline", () => {
    expect(dayLabel("2026-12-13T09:00:00Z", now)).toBe("Today");
    expect(dayLabel("2026-12-12T12:00:00Z", now)).toBe("Yesterday");
  });
});
