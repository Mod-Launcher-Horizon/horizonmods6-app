import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import type { GameStatus } from "./ipc/contract";
import { MockBackend } from "./ipc/mock";
import { createAppStore } from "./state/store";

describe("game folders", () => {
  it("keeps the game the scan found when an older answer arrives after it, and shows it before the library is there", async () => {
    const backend = new MockBackend({ simulate: false });
    const found = await backend.game.status();
    let older: (s: GameStatus) => void = () => undefined;
    vi.spyOn(backend.game, "status").mockImplementation(() => new Promise((r) => { older = r; }));
    const store = createAppStore(backend);
    const loading = store.getState().refresh();
    await waitFor(() => expect(backend.game.status).toHaveBeenCalled());
    (backend as unknown as { emit(e: string, p: unknown): void }).emit("game", found);
    older({ ...found, installs: [], activeId: null });
    await loading;
    expect(store.getState().game?.installs).toHaveLength(found.installs.length);

    // asked again, with nothing newer: the answer counts, and does not wait for the library
    vi.spyOn(backend.library, "list").mockImplementation(() => new Promise(() => undefined));
    void store.getState().refresh();
    await waitFor(() => expect(backend.library.list).toHaveBeenCalled());
    older({ ...found, running: true });
    await waitFor(() => expect(store.getState().game?.running).toBe(true));
  });

  it("switches to another folder and removes one that was added by hand, after asking", async () => {
    const backend = new MockBackend({ simulate: false });
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/settings"]}><App backend={backend} /></MemoryRouter>);
    await user.click(await screen.findByRole("button", { name: "Add a game folder" }));
    expect(await screen.findAllByRole("button", { name: "Remove from the list" })).toHaveLength(1); // not for installs that were found
    await user.click(screen.getByRole("button", { name: "Use this one: steam" }));
    await waitFor(async () => expect((await backend.game.status()).activeId).toBe("steam-1"));
    await user.click(screen.getByRole("button", { name: "Remove from the list" }));
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Remove from the list" })).toBeNull());
    expect((await backend.game.status()).installs.map((i) => i.id)).toEqual(["steam-1", "epic-1"]);
  });

  it("says on Home that the game build is not known yet, and names the mods with code", async () => {
    const backend = new MockBackend({ simulate: false });
    const status = await backend.game.status();
    const list = await backend.library.list();
    const on = list.find((m) => m.enabled)!;
    vi.spyOn(backend.library, "list").mockResolvedValue(list.map((m) => (m.ident === on.ident ? { ...m, nativeCode: true } : m)));
    vi.spyOn(backend.game, "status").mockResolvedValue({ ...status, atlas: "unknown-build", hooks: [] });
    render(<MemoryRouter><App backend={backend} /></MemoryRouter>);
    const note = await screen.findByText(/does not know your game build/);
    await waitFor(() => expect(note.closest(".note")).toHaveTextContent(on.title));
  });
});
