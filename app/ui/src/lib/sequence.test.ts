import { describe, expect, it } from "vitest";
import type { Clash, LibraryMod } from "../ipc/contract";
import { autoSort, computeClashes, horizonSegments, moveFree, moveItem } from "./sequence";

const mod = (ident: string, extra: Partial<LibraryMod> = {}) =>
  ({ ident, title: ident, enabled: true, files: [], needs: [], clashes: [], loadAfter: [], compat: "compatible", ...extra }) as LibraryMod;

describe("sequence", () => {
  it("moves items and ignores out-of-range moves", () => {
    expect(moveItem(["a", "b", "c"], 0, 2)).toEqual(["b", "c", "a"]);
    expect(moveItem(["a", "b"], 0, 5)).toEqual(["a", "b"]);
  });

  it("sorts dependencies first, keeps locked slots, reports cycles", () => {
    const mods = [mod("a", { needs: ["c"] }), mod("b"), mod("c")];
    expect(autoSort(["a", "b", "c"], [], mods).order).toEqual(["b", "c", "a"]);
    expect(autoSort(["a", "b", "c"], ["b"], mods).order[1]).toBe("b");
    const loop = [mod("x", { loadAfter: ["y"] }), mod("y", { loadAfter: ["x"] })];
    expect(autoSort(["x", "y"], [], loop).cycle).toEqual(["x", "y"]);
  });

  it("explains file clashes, declared clashes and cycles; later mod wins", () => {
    const mods = [mod("a", { files: ["f"] }), mod("b", { files: ["f"], clashes: ["c"] }), mod("c"), mod("off", { files: ["f"], enabled: false })];
    const cl = computeClashes(["a", "b", "c", "off"], mods);
    expect(cl.map((c) => c.kind)).toEqual(["file", "declared"]);
    expect(cl[0]?.winner).toBe("b");
    expect(computeClashes(["x", "y"], [mod("x", { loadAfter: ["y"] }), mod("y", { loadAfter: ["x"] })])[0]?.kind).toBe("cycle");
  });

  it("builds the load horizon", () => {
    const mods = [mod("a"), mod("b", { enabled: false }), mod("c", { compat: "needs-update" })];
    expect(horizonSegments(["a", "b", "c"], mods, [])).toEqual(["ok", "off", "warn"]);
    expect(horizonSegments(["a", "b", "c"], mods, [{ idents: ["a", "c"] } as Clash])).toEqual(["clash", "off", "clash"]);
  });
});

describe("moving past locked rows", () => {
  it("steps over them and keeps every locked row in its slot", () => {
    expect(moveFree(["lock", "a", "b"], ["lock"], 1, 0)).toEqual(["lock", "a", "b"]);
    expect(moveFree(["a", "lock", "b"], ["lock"], 0, 1)).toEqual(["b", "lock", "a"]);
    expect(moveFree(["a", "lock", "b", "c"], ["lock"], 3, 0)).toEqual(["c", "lock", "a", "b"]);
    expect(moveFree(["a", "b", "lock"], ["lock"], 0, 2)).toEqual(["a", "b", "lock"]);
    expect(moveFree(["a", "b", "c"], [], 0, 2)).toEqual(["b", "c", "a"]);
    expect(moveFree(["lock", "a", "b"], ["lock"], 0, 2)).toEqual(["lock", "a", "b"]);
  });
});
