import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const css = readFileSync("src/styles.css", "utf8");

describe("what can be selected and copied", () => {
  it("makes the interface unselectable and lists the content that stays selectable", () => {
    expect(css).toMatch(/body \{[^}]*user-select: none/);
    const allowed = css.slice(css.lastIndexOf("body { -webkit-user-select: none"));
    for (const sel of ["input", "textarea", ".mv-head h3", ".mv-cols", ".mv-lead", ".note", ".lg-text", ".profile-bio", ".crash", ".ws-path"]) {
      expect(allowed, sel).toContain(sel);
    }
    expect(allowed).toMatch(/user-select: text/);
  });
});
