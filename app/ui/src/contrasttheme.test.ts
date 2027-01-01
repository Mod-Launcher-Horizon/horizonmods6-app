import { readFileSync } from "node:fs";
import { expect, it } from "vitest";

const css = readFileSync("src/styles.css", "utf8");
/** What the sheet says inside `@media (forced-colors: active)`, where every background that is no system colour is dropped. */
const forced = [...css.matchAll(/@media \(forced-colors: active\) \{([\s\S]*?)\r?\n\}/g)].map((m) => m[1]).join("\n");
const rules = (selector: string) => [...forced.matchAll(/([^{}]+)\{([^{}]*)\}/g)].filter((m) => m[1]!.split(",").some((s) => s.trim() === selector)).map((m) => m[2]).join(" ");

it.each([".switch[aria-checked=\"true\"]", ".dot-on", ".tab.active", ".side-link.active", ".segmented button.on", ".steps i.on"])("%s can be told from the rest in a Windows contrast theme", (selector) => {
  expect(rules(selector)).toMatch(/background: Highlight/);
});
it.each([".switch", ".dot", ".seg", "progress"])("%s has an edge in a Windows contrast theme", (selector) => {
  expect(rules(selector)).toMatch(/border: 1px solid (ButtonText|CanvasText)/);
});
