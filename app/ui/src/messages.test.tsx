import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { afterEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";
import { createAppStore } from "./state/store";

afterEach(() => vi.restoreAllMocks());

it("a lasting message said again stands once, and after the others", () => {
  const s = createAppStore(new MockBackend({ simulate: false })).getState;
  const run = vi.fn();
  s().toast("error", "A is in the way", true);
  s().toast("info", "B needs a tool", true);
  s().toast("error", "A is in the way", true, { label: "Show", run });
  expect(s().toasts.map((t) => t.text)).toEqual(["B needs a tool", "A is in the way"]);
  expect(s().toasts[1]!.action?.run).toBe(run);
  s().toast("error", "C is in the way", true); // another text is another message
  expect(s().toasts).toHaveLength(3);
});

it("the newest message is scrolled to, below lasting ones that fill the space", async () => {
  // jsdom lays nothing out: the row of messages says it is taller than what it shows
  vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockImplementation(function (this: HTMLElement) { return this.classList.contains("toasts") ? 40 * this.children.length : 0; });
  const backend = new MockBackend({ simulate: false });
  backend.notices = ["one", "two", "three", "four", "five", "six"].map((body, id) => ({ id, kind: "info", body, createdAt: "2026-12-30T10:00:00Z" }));
  vi.spyOn(backend.apply, "resetToStock").mockRejectedValue(new Error("The game is running. Close it first."));
  render(<MemoryRouter initialEntries={["/"]}><App backend={backend} /></MemoryRouter>);
  const row = await screen.findByRole("region", { name: "Notifications" });
  await waitFor(() => expect(row.scrollTop).toBe(40 * row.children.length));
  const before = row.children.length;
  row.scrollTop = 0; // they read from the top, and press something that fails
  await act(async () => void fireEvent.click(screen.getByRole("button", { name: "Reset to stock" })));
  await waitFor(() => expect(row.children.length).toBeGreaterThan(before));
  expect(row.scrollTop).toBe(40 * row.children.length);
});
