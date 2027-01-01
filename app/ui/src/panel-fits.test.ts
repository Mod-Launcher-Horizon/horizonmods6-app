import { readFileSync } from "node:fs";
import { expect, it } from "vitest";

// jsdom lays nothing out, so this reads the sheet; measured in a browser at 834, 960 and 1280 px when it was written
const css = readFileSync("src/styles.css", "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
/** What the last rule for `selector` in a window under 900 px says. */
const narrow = (selector: string) => {
  const blocks = [...css.matchAll(/@media \(max-width: 900px\) \{((?:[^{}]*\{[^{}]*\})*)/g)].map((m) => m[1]!).join(" ");
  return [...blocks.matchAll(/([^{}]+)\{([^{}]*)\}/g)].filter((m) => m[1]!.trim() === selector).at(-1)?.[2] ?? "";
};

it("the game's card fits the narrow panel of a small window", () => {
  expect(narrow(".body:has(table.list) .panel-side")).toMatch(/width: 168px/);
  // the card brings its own edges: the panel's would be added to them and push the name out
  expect(narrow(".body:has(table.list) .panel-side:has(.game-banner)")).toMatch(/padding: 0;/);
  const [, edge] = narrow(".body:has(table.list) .game-head").match(/padding: 0 (\d+)px/) ?? [];
  const [, gap] = narrow(".body:has(table.list) .game-head").match(/gap: (\d+)px/) ?? [];
  const [, icon] = narrow(".body:has(table.list) .game-head .game-icon").match(/width: (\d+)px/) ?? [];
  // what is left for "Game" in its 20 px letters, which are 60 px wide
  expect(168 - 2 * Number(edge) - Number(gap) - Number(icon) - 12).toBeGreaterThanOrEqual(60);
  expect(narrow(".body:has(table.list) .game-facts > div:has(.game-path)")).toMatch(/flex-direction: column/);
});
