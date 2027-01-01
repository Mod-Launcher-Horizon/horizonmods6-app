import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter, useLocation } from "react-router";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { PORTS_EVENT } from "./components/GamePorts";
import { MockBackend } from "./ipc/mock";

let at = "";
function Where() { const l = useLocation(); at = l.pathname + l.search; return null; }
const start = (backend: MockBackend) => render(<MemoryRouter initialEntries={["/"]}><Where /><App backend={backend} /></MemoryRouter>);
const tour = () => screen.findByRole("dialog", { name: "Tutorial" }, { timeout: 5000 });
const closed = () => waitFor(() => expect(screen.queryByRole("dialog", { name: "Tutorial" })).toBeNull());

describe("the tour of a first start", () => {
  beforeEach(() => localStorage.removeItem("hz.tour"));

  it("gives back the mod whose link started the launcher", async () => {
    const backend = new MockBackend({ simulate: false });
    vi.spyOn(backend.system, "pendingLink").mockResolvedValueOnce({ kind: "mod", ident: "kestrel/pulse-hook-kit" });
    start(backend);
    await tour();
    await waitFor(() => expect(at).toBe("/")); // the tour begins at Home
    fireEvent.keyDown(window, { key: "Escape" });
    await waitFor(() => expect(at).toBe("/discover?mod=kestrel/pulse-hook-kit"));
  });

  it("gives back a link opened while it runs, and only once", async () => {
    const backend = new MockBackend({ simulate: false });
    start(backend);
    await tour();
    act(() => (backend as unknown as { emit(e: string, p: unknown): void }).emit("deeplink", { kind: "bundle", code: "DUSK23" }));
    for (let n = 0; n < 4; n++) fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(at).toBe("/garage");
    fireEvent.click(screen.getByRole("button", { name: "Skip" }));
    await waitFor(() => expect(at).toBe("/bundle/DUSK23"));
    act(() => void window.dispatchEvent(new Event("hz:tour")));
    await tour();
    fireEvent.keyDown(window, { key: "Escape" });
    await closed();
    expect(at).toBe("/");
  });

  it("keeps windows that open by themselves back until it is closed", async () => {
    const backend = new MockBackend({ simulate: false });
    start(backend);
    await tour();
    act(() => void window.dispatchEvent(new Event(PORTS_EVENT)));
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
    fireEvent.keyDown(window, { key: "Escape" });
    expect(await screen.findByRole("dialog", { name: /ports/i })).toBeInTheDocument();
    expect(screen.queryByRole("dialog", { name: "Tutorial" })).toBeNull();
  });

  it("makes way for the search that its last step names", async () => {
    start(new MockBackend({ simulate: false }));
    await tour();
    fireEvent.keyDown(window, { key: "k", ctrlKey: true });
    await closed();
    expect(screen.getByRole("dialog")).toContainElement(document.activeElement as HTMLElement);
  });
});
