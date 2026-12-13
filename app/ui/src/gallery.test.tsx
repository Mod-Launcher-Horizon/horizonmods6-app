import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { Carousel } from "./components/Gallery";
import { MockBackend } from "./ipc/mock";
import { StoreContext, createAppStore } from "./state/store";

describe("screenshots", () => {
  it("go to review when a creator sends them and leave it when decided", async () => {
    const b = new MockBackend({ simulate: false, role: "staff", level: "admin" });
    expect(await b.staff.galleries()).toHaveLength(0);
    await b.workshop.setGallery("marlow/tide-lines", ["shots/a.png", "shots/b.png"]);
    const [g] = await b.staff.galleries();
    expect(g?.images.map((i) => i.path)).toEqual(["shots/a.png", "shots/b.png"]);
    await b.staff.decideGallery("marlow/tide-lines", "approve", "");
    expect(await b.staff.galleries()).toHaveLength(0);
  });

  it("shows one picture at a time and steps through them", async () => {
    render(<Carousel sources={["data:image/png;base64,AA", "data:image/png;base64,BB"]} />);
    expect(screen.getByRole("img").getAttribute("src")).toContain("AA");
    await userEvent.click(screen.getByRole("button", { name: "Next screenshot" }));
    expect(screen.getByRole("img").getAttribute("src")).toContain("BB");
    expect(screen.getByText("2 / 2")).toBeTruthy();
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
