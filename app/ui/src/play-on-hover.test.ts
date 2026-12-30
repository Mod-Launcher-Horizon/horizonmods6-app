// @vitest-environment jsdom
import { describe, expect, it } from "vitest";
import { playOnHover } from "./lib/playOnHover";

describe("moving pictures", () => {
  it("play only while the pointer is on their profile", () => {
    document.body.innerHTML = '<div data-motion><span id="name">n</span><img src="/a?v=f1&a=1"><img src="/b?v=f2"></div><p id="out">x</p>';
    const stop = playOnHover();
    const [moving, plain] = [...document.querySelectorAll("img")];
    const fire = (id: string) => document.getElementById(id)!.dispatchEvent(new MouseEvent("pointerover", { bubbles: true }));
    fire("name");
    expect(moving!.getAttribute("src")).toBe("/a?v=f1&a=1&play=1");
    expect(plain!.getAttribute("src")).toBe("/b?v=f2");
    fire("out");
    expect(moving!.getAttribute("src")).toBe("/a?v=f1&a=1");
    stop();
  });
});
