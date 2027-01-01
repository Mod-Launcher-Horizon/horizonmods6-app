import { readFileSync } from "node:fs";
import { expect, it } from "vitest";

// jsdom lays nothing out and scrolls nothing, so this reads the sheet; tried in a browser at 834, 960 and 1280 px, with 10 and with 60 mods
const css = readFileSync("src/styles.css", "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
const rules = (selector: string) => [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)].filter((m) => m[1]!.split(",").some((s) => s.trim() === selector)).map((m) => m[2]!).join(" ");

it("nothing that scrolls to a part of a page can move the whole window", () => {
  const root = rules("#root");
  // `hidden` stops the wheel but not scrollIntoView; `clip` stops both
  expect([...root.matchAll(/overflow: (\w+)/g)].at(-1)?.[1]).toBe("clip");
  // and what is placed on the page counts as inside it, not as part of the document behind
  expect(root).toMatch(/position: relative/);
});

it("the tabs leave room for the bell and the window's buttons in the smallest window", () => {
  const tab = css.match(/@media \(max-width: 880px\) \{ \.tab \{ padding: 0 (\d+)px; \} \}/);
  // 834 px are 20 short with the 10 px on both sides of the four tabs
  expect(4 * 2 * (10 - Number(tab?.[1]))).toBeGreaterThanOrEqual(20);
});
