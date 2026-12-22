import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { Carousel } from "./components/Gallery";
import { ModTile, type ModLook } from "./components/ModView";
import { MockBackend } from "./ipc/mock";
import { forgetShots } from "./lib/shots";
import { StoreContext, createAppStore } from "./state/store";

describe("screenshots", () => {
  it("shows one picture at a time and steps through them", async () => {
    render(<Carousel sources={["data:image/png;base64,AA", "data:image/png;base64,BB"]} />);
    expect(screen.getByRole("img").getAttribute("src")).toContain("AA");
    await userEvent.click(screen.getByRole("button", { name: "Next screenshot" }));
    expect(screen.getByRole("img").getAttribute("src")).toContain("BB");
    expect(screen.getByText("2 / 2")).toBeTruthy();
  });
});

describe("a screenshot that can't be loaded (issue 44)", () => {
  it("shows a plain panel instead of a black frame, in the strip and the large view too", async () => {
    const { container } = render(<Carousel sources={["https://x.invalid/one.png", "data:image/png;base64,BB"]} />);
    fireEvent.error(screen.getByRole("img", { name: "Screenshots, 1 of 2" }));
    expect(screen.getByRole("img", { name: "Screenshots, 1 of 2: couldn't be loaded" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "View larger" })).toBeNull(); // nothing to open larger on the slide shown
    // its small one in the strip too (the same picture), not the other
    expect(container.querySelectorAll(".gallery-thumb-missing")).toHaveLength(1);
    expect(container.querySelectorAll(".gallery-thumb img")).toHaveLength(1);
    // the other one still works, and the large view steps back to the panel
    await userEvent.click(screen.getByRole("button", { name: "Next screenshot" }));
    expect(screen.getByRole("img", { name: "Screenshots, 2 of 2" }).getAttribute("src")).toContain("BB");
    await userEvent.click(screen.getByRole("button", { name: "View larger" }));
    const large = screen.getByRole("dialog", { name: "Screenshots, large" });
    fireEvent.keyDown(large, { key: "ArrowLeft" });
    expect(within(large).getByRole("img", { name: "Screenshots, 1 of 2: couldn't be loaded" })).toBeTruthy();
  });
  it("notices a picture that failed before it was on the page (no error event reaches React then)", () => {
    const blocked = (el: HTMLImageElement) => (el.getAttribute("src") ?? "").includes("blocked");
    const props = { complete: (el: HTMLImageElement) => blocked(el), naturalWidth: (el: HTMLImageElement) => (blocked(el) ? 0 : 640), currentSrc: (el: HTMLImageElement) => (blocked(el) ? el.getAttribute("src") : "") };
    const saved = Object.keys(props).map((k) => [k, Object.getOwnPropertyDescriptor(HTMLImageElement.prototype, k)] as const);
    for (const [k, get] of Object.entries(props)) Object.defineProperty(HTMLImageElement.prototype, k, { configurable: true, get() { return get(this); } });
    try {
      const { container } = render(<Carousel sources={["http://localhost:8787/blocked.png", "data:image/png;base64,BB"]} />);
      expect(screen.getByRole("img", { name: "Screenshots, 1 of 2: couldn't be loaded" })).toBeTruthy();
      expect(container.querySelectorAll(".gallery-thumb-missing")).toHaveLength(1);
      expect(container.querySelectorAll(".gallery-missing")).toHaveLength(1); // the working one is not touched
    } finally {
      for (const [k, d] of saved) { if (d) Object.defineProperty(HTMLImageElement.prototype, k, d); else delete (HTMLImageElement.prototype as unknown as Record<string, unknown>)[k]; }
    }
  });
  it("keeps the panel when the page hands over the same pictures again, and forgets it for new ones", () => {
    const { rerender } = render(<Carousel sources={["https://x.invalid/one.png"]} />);
    fireEvent.error(screen.getByRole("img", { name: "Screenshots, 1 of 1" }));
    rerender(<Carousel sources={["https://x.invalid/one.png"]} />); // a new array, the same picture
    expect(screen.getByRole("img", { name: "Screenshots, 1 of 1: couldn't be loaded" })).toBeTruthy();
    rerender(<Carousel sources={["data:image/png;base64,CC"]} />);
    expect(screen.getByRole("img", { name: "Screenshots, 1 of 1" }).getAttribute("src")).toContain("CC");
  });
});

describe("carousel", () => {
  const two = ["data:image/png;base64,AA", "data:image/png;base64,BB"];
  it("jumps to a picture from the strip of small ones", async () => {
    render(<Carousel sources={two} />);
    await userEvent.click(screen.getByRole("button", { name: "Show screenshot 2" }));
    expect(screen.getByRole("img", { name: /2 of 2/ }).getAttribute("src")).toContain("BB");
  });
  it("moves on by itself every 5 seconds, waits while the pointer is on it, and starts the 5 seconds again after a click", () => {
    vi.useFakeTimers();
    try {
      render(<Carousel sources={two} />);
      const shown = () => screen.getByRole("img", { name: /of 2/ }).getAttribute("src");
      expect(shown()).toContain("AA");
      act(() => { vi.advanceTimersByTime(4900); });
      expect(shown()).toContain("AA");
      act(() => { vi.advanceTimersByTime(200); });
      expect(shown()).toContain("BB");
      fireEvent.mouseEnter(screen.getByRole("group", { name: "Screenshots" }));
      act(() => { vi.advanceTimersByTime(20000); });
      expect(shown()).toContain("BB");
      fireEvent.mouseLeave(screen.getByRole("group", { name: "Screenshots" }));
      act(() => { vi.advanceTimersByTime(5100); });
      expect(shown()).toContain("AA");
    } finally {
      vi.useRealTimers();
    }
  });
  it("slides the strip of pictures to the next one instead of swapping it", async () => {
    const { container } = render(<Carousel sources={two} />);
    const track = container.querySelector<HTMLElement>(".gallery-track")!;
    expect(track.style.transform).toMatch(/^translateX\(-?0%\)$/); // jsdom writes -0 as 0
    await userEvent.click(screen.getByRole("button", { name: "Next screenshot" }));
    expect(track.style.transform).toBe("translateX(-100%)");
  });
  it("opens the picture large, steps in it, and Esc closes only the large view", async () => {
    render(<Carousel sources={two} />);
    await userEvent.click(screen.getByRole("button", { name: "View larger" }));
    const big = screen.getByRole("dialog", { name: "Screenshots, large" });
    expect(within(big).getByRole("img").getAttribute("src")).toContain("AA");
    await userEvent.click(within(big).getByRole("button", { name: "Next screenshot" }));
    expect(within(big).getByRole("img").getAttribute("src")).toContain("BB");
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByRole("img", { name: /2 of 2/ })).toBeTruthy();
  });
});

describe("tile picture", () => {
  const mod: ModLook = { ident: "marlow/x", title: "X", blurb: "By marlow. X.", class: "asset", nsfw: false, owner: "marlow", rev: "1.0.0", builds: [], topics: [], installs: 5 };
  const shown = (m: ModLook, shots?: string[]) => {
    forgetShots();
    const backend = new MockBackend({ simulate: false });
    if (shots) vi.spyOn(backend.catalog, "gallery").mockResolvedValue(shots);
    return { backend, ...render(<StoreContext.Provider value={{ store: createAppStore(backend), backend }}><ModTile mod={m} foot={null} /></StoreContext.Provider>) };
  };
  it("shows the first screenshot and falls back to the generated art when it cannot load", () => {
    const { container } = shown({ ...mod, cover: "https://example.test/c.png" }, []);
    const img = container.querySelector("img.cover-img")!;
    expect(img.getAttribute("src")).toBe("https://example.test/c.png");
    fireEvent.error(img);
    expect(container.querySelector("img.cover-img")).toBeNull();
    expect(container.querySelector("svg")).not.toBeNull();
  });
  it("uses the generated art when there is no screenshot", async () => {
    const { container, backend } = shown({ ...mod, cover: null }, []);
    await waitFor(() => expect(backend.catalog.gallery).toHaveBeenCalledWith("marlow/x", 1));
    expect(container.querySelector("img")).toBeNull();
  });
  it("asks the server for the first picture when the list gave none, which is how an 18+ mod gets one", async () => {
    forgetShots();
    const { container, backend } = shown({ ...mod, ident: "marlow/adult", nsfw: true, cover: null }, ["data:image/png;base64,AA"]);
    await waitFor(() => expect(container.querySelector("img.cover-img")?.getAttribute("src")).toBe("data:image/png;base64,AA"));
    expect(backend.catalog.gallery).toHaveBeenCalledWith("marlow/adult", 1);
  });
  it("loads again after the pictures of the mod changed", async () => {
    forgetShots();
    const { container, backend } = shown({ ...mod, ident: "marlow/changes", cover: null }, ["data:image/png;base64,AA"]);
    await waitFor(() => expect(container.querySelector("img.cover-img")?.getAttribute("src")).toBe("data:image/png;base64,AA"));
    vi.spyOn(backend.catalog, "gallery").mockResolvedValue(["data:image/png;base64,BB"]);
    act(() => forgetShots("marlow/changes"));
    await waitFor(() => expect(container.querySelector("img.cover-img")?.getAttribute("src")).toBe("data:image/png;base64,BB"));
  });
});

describe("review results", () => {
  it("are announced when a version leaves review, and not for versions that were already decided", async () => {
    const b = new MockBackend({ simulate: false });
    const store = createAppStore(b);
    const project = (status: "in_review" | "published") => [{ id: "p", ident: "marlow/x", title: "X", folder: null, adult: false, versions: [{ rev: "1.0.0", channel: "release" as const, status, note: null, at: "", size: 1, downloads: 0 }] }];
    const emit = (p: unknown) => (b as unknown as { emit(e: string, p: unknown): void }).emit("workshop", p);
    emit(project("in_review"));
    expect(store.getState().toasts).toHaveLength(0);
    emit(project("published"));
    expect(store.getState().toasts.map((t) => t.text)).toEqual(["X 1.0.0 is live in Discover"]);
    emit(project("published"));
    expect(store.getState().toasts).toHaveLength(1);
  });
});

describe("error boundary", () => {
  it("shows the error instead of an empty window", async () => {
    const { ErrorBoundary } = await import("./components/ErrorBoundary");
    const Boom = () => { throw new Error("kaboom"); };
    const quiet = vi.spyOn(console, "error").mockImplementation(() => undefined);
    const backend = new MockBackend();
    render(<StoreContext.Provider value={{ store: createAppStore(backend), backend }}><ErrorBoundary><Boom /></ErrorBoundary></StoreContext.Provider>);
    expect(screen.getByRole("alert").textContent).toContain("kaboom");
    expect(screen.getByRole("button", { name: "Send issue" })).toBeTruthy();
    quiet.mockRestore();
  });
});

describe("issue link", () => {
  it("holds the error and no personal data", async () => {
    const { issueUrl } = await import("./lib/issue");
    const u = new URL(issueUrl(new Error("kaboom"), "#/workshop"));
    expect(u.origin + u.pathname).toBe("https://github.com/Mod-Launcher-Horizon/horizonmods6-app/issues/new");
    expect(u.searchParams.get("body")).toContain("kaboom");
    expect(u.toString().length).toBeLessThan(6000);
  });
});

describe("publishing from a repository", () => {
  it("sends the path inside the repository and the new version waits for review", async () => {
    const b = new MockBackend({ simulate: false, role: "creator" });
    const [p] = await b.workshop.projects();
    const after = await b.workshop.publishFromRepo({ projectId: p!.id, packPath: "packs/low-tide-traffic-1.5.0.hzpack", channel: "release", changelog: "More tide" });
    expect(after.versions[0]).toMatchObject({ rev: "1.5.0", status: "in_review" });
    expect(await b.workshop.capabilities()).toMatchObject({ repoPacks: true });
  });
});
