import { coverArt } from "@horizon/ui";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { counted } from "./components/ModView";
import { MockBackend } from "./ipc/mock";
import { hzpackPaths } from "./lib/files";
import { THEMES, applyTheme, getTheme } from "./lib/theme";

describe("cover art", () => {
  it("is stable per seed, differs between seeds and keeps the planet in the visible band", () => {
    expect(coverArt("tidal/neon-drive")).toEqual(coverArt("tidal/neon-drive"));
    expect(coverArt("a/b")).not.toEqual(coverArt("c/d"));
    for (const seed of ["a", "b", "c", "d", "e", "f", "g", "h"]) {
      const { planet } = coverArt(seed);
      expect(planet.x).toBeGreaterThanOrEqual(62);
      expect(planet.x).toBeLessThanOrEqual(138);
      expect(planet.y).toBeGreaterThanOrEqual(44);
      expect(planet.y).toBeLessThanOrEqual(56);
    }
  });
});

describe("counts", () => {
  it("say one install and two installs", () => {
    expect([0, 1, 2, 999, 1000, 9_960, 12_345, 999_499, 999_500, 12_000_000].map((n) => counted(n, "install"))).toEqual(["0", "1", "2", "999", "1K", "10K", "12K", "999K", "1M", "12M"].map((n) => `${n} ${n === "1" ? "install" : "installs"}`));
  });
});

describe("theme", () => {
  it("applies a theme to the document and remembers it", () => {
    const store = new Map<string, string>();
    vi.stubGlobal("localStorage", { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => void store.set(k, v) });
    for (const t of THEMES) {
      applyTheme(t.id);
      expect(document.documentElement.dataset.theme).toBe(t.id);
      expect(getTheme()).toBe(t.id);
    }
    store.set("hz.theme", "nonsense");
    expect(getTheme()).toBe("black");
    // "violet" was saved on every start before the new look, so it was never a choice; a picked theme stays
    store.set("hz.theme", "violet");
    expect(getTheme()).toBe("black");
    store.set("hz.theme", "midnight");
    expect(getTheme()).toBe("midnight");
    vi.unstubAllGlobals();
  });
});

describe("theme setting", () => {
  it("offers the new look first and the former one as OG", async () => {
    render(<MemoryRouter initialEntries={["/settings"]}><App backend={new MockBackend()} /></MemoryRouter>);
    const group = await screen.findByRole("radiogroup", { name: "Theme" });
    expect([...group.querySelectorAll("button")].map((b) => b.textContent)).toEqual(["Black", "OG", "Midnight", "Dusk"]);
  });
});

describe("game picker", () => {
  it("adds the chosen folder as the active game and shows its icon right away", async () => {
    const backend = new MockBackend();
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/settings"]}><App backend={backend} /></MemoryRouter>);
    await user.click(await screen.findByRole("button", { name: /Add a game folder|Choose game folder/ }));
    await waitFor(async () => {
      const g = await backend.game.status();
      expect(g.installs.at(-1)?.store).toBe("manual");
      expect(g.activeId).toBe(g.installs.at(-1)?.id);
      expect(g.installs.at(-1)?.icon).toBeTruthy();
    });
  });
});

describe("drag and drop", () => {
  it("keeps only .hzpack files, any letter case", () => {
    expect(hzpackPaths(["C:/a/Neon.hzpack", "C:/a/readme.txt", "D:/x/PACK.HZPACK", "C:/a/hzpack"])).toEqual(["C:/a/Neon.hzpack", "D:/x/PACK.HZPACK"]);
  });
});
