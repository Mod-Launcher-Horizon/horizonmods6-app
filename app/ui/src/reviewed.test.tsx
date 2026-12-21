import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import type { Events, LibraryMod } from "./ipc/contract";
import { MockBackend } from "./ipc/mock";

const emit = (b: MockBackend, e: keyof Events, p: unknown) => (b as unknown as { emit(e: string, p: unknown): void }).emit(e, p);

describe("a new index of reviewed releases", () => {
  it("shows a mod that was revoked while it was off, without a restart", async () => {
    const backend = new MockBackend({ simulate: false });
    let list: LibraryMod[] = await backend.library.list();
    vi.spyOn(backend.library, "list").mockImplementation(async () => list);
    const first = list[0]!;
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/garage"]}><App backend={backend} /></MemoryRouter>);
    await user.click((await screen.findAllByText(first.title))[0]!);
    list = list.map((m, i) => (i === 0 ? { ...m, enabled: false, revoked: "broken", otherRevs: ["0.9.0"], revokedRevs: [m.rev] } : m));
    emit(backend, "library", null);
    expect(await screen.findByText(/\(it breaks the game or other mods\)/)).toBeInTheDocument();
    expect(screen.getByRole("option", { name: `Pin ${first.rev} (revoked)` })).toBeDisabled();
    expect(screen.getByRole("option", { name: "Pin 0.9.0" })).toBeEnabled();

    list = list.map((m, i) => (i === 0 ? { ...m, revoked: "withdrawn" } : m));
    emit(backend, "library", null);
    expect(await screen.findByText("Withdrawn by its creator")).toBeInTheDocument();
    expect(screen.queryByText("Revoked by HorizonMods moderators")).toBeNull();
  });

  it("says that an expired list that was fetched just now is on HorizonMods' side", async () => {
    const backend = new MockBackend({ simulate: false });
    let state: "fresh" | "expired" = "fresh";
    vi.spyOn(backend.updates, "indexStatus").mockImplementation(async () => ({ enabled: true, state, seq: 1, fetchedAt: new Date().toISOString() }));
    render(<MemoryRouter initialEntries={["/"]}><App backend={backend} /></MemoryRouter>);
    await screen.findByRole("heading", { level: 1 });
    state = "expired";
    emit(backend, "library", null);
    expect(await screen.findByText(/on our side, not your connection/)).toBeInTheDocument();
    state = "fresh";
    emit(backend, "library", null);
    await waitFor(() => expect(screen.queryByText(/on our side/)).toBeNull());
  });
});
