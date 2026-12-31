import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { MockBackend } from "../ipc/mock";
import { createAppStore, StoreContext } from "../state/store";
import { Markdown } from "./Markdown";

describe("a creator's Markdown in the launcher", () => {
  it("opens https links in the browser, never in the launcher, and shows nowhere else to go", async () => {
    const backend = new MockBackend({ simulate: false });
    const open = vi.spyOn(backend.system, "openUrl").mockResolvedValue(undefined);
    const { container } = render(<StoreContext.Provider value={{ store: createAppStore(backend), backend }}><Markdown text={"# Setup\n\n[the guide](https://evil.example/x) [no](javascript:alert(1)) ![p](https://example.org/p.png)"} /></StoreContext.Provider>);
    expect(container.querySelector("a, img")).toBeNull();
    expect(screen.getByRole("heading", { name: "Setup" })).toBeInTheDocument();
    expect(screen.getByText("(evil.example)")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "no" })).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "the guide" }));
    expect(open).toHaveBeenCalledWith("https://evil.example/x");
  });

  it("reads in the order it was written, however the turning marks are typed", () => {
    const backend = new MockBackend({ simulate: false });
    for (const mark of ["\u202e", "&#x202e;", "&#8238;", "&#x20&#x202e;2e;", "\u202e&#x20\u202e2E;", "&#82&#8238;38;"]) {
      const { container, unmount } = render(<StoreContext.Provider value={{ store: createAppStore(backend), backend }}><Markdown text={`[${mark}moc.elpmaxe//:sptth](https://evil.example/x) ![${mark}a](https://a.example/p.png) \`${mark}b\``} /></StoreContext.Provider>);
      expect(container.textContent, mark).not.toMatch(/[\u202A-\u202E\u2066-\u2069]/);
      expect(container.textContent).toContain("(evil.example)");
      unmount();
    }
  });
});
