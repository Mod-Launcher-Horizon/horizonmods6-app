import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

// jsdom lays nothing out, so this reads the sheet; measured in a browser at 834, 960 and 1280 px when it was written
const css = readFileSync("src/styles.css", "utf8");
const plain = css.replace(/@media[^{]*\{(?:[^{}]*\{[^{}]*\})*[^{}]*\}/g, "").replace(/\/\*[\s\S]*?\*\//g, "");
const rules = (selector: string) => [...plain.matchAll(/([^{}]+)\{([^{}]*)\}/g)].filter((m) => m[1]!.split(/,(?![^(]*\))/).some((s) => s.trim() === selector)).map((m) => m[2]).join(" ");

describe("a name that is one long word", () => {
  it.each([".row-card > .grow", ".list td .row-link", ".seq-row > .grow", ".dialog-head h2", ".list td:has(> .row-link) strong"])("breaks in %s", (selector) => {
    expect(rules(selector)).toMatch(/overflow-wrap: anywhere/);
  });
  it.each([".panel-side", ".dialog-body"])("breaks in %s only when it has no other way to fit, so a number beside it stays whole", (selector) => {
    expect(rules(selector)).toMatch(/overflow-wrap: break-word/);
    expect(rules(selector)).not.toMatch(/overflow-wrap: anywhere/);
  });
  it("is not held on one line in the Garage", () => {
    expect([...rules(".list td:has(> .row-link) strong").matchAll(/white-space: (\w+)/g)].at(-1)?.[1]).toBe("normal");
  });
});

it("the field that renames a loadout has the row to itself", () => {
  expect(rules(".row-card > .grow:has(form.ws-row)")).toMatch(/flex-basis: 100%/);
  expect(rules(".row-card form.ws-row .input")).toMatch(/width: 100%/);
});
