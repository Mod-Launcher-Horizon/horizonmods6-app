import { describe, expect, it, vi } from "vitest";
import { MockBackend } from "./ipc/mock";
import { createAppStore } from "./state/store";

describe("the active game changing", () => {
  it("reloads the mods and loadouts, which belong to the game (issue 81)", async () => {
    const backend = new MockBackend({ simulate: false });
    const store = createAppStore(backend);
    await store.getState().refresh();
    const lists = vi.spyOn(backend.loadouts, "list");
    const status = await backend.game.status();
    // the same game again: nothing to reload
    (backend as unknown as { emit(e: "game", p: unknown): void }).emit("game", status);
    expect(lists).not.toHaveBeenCalled();
    // found or switched: the app was showing the placeholder game's lists
    lists.mockResolvedValueOnce([{ id: "9", name: "Night drive", active: true, enabledCount: 2, updatedAt: "2027-01-15T00:00:00Z" }]);
    (backend as unknown as { emit(e: "game", p: unknown): void }).emit("game", { ...status, activeId: "manual-other" });
    await vi.waitFor(() => expect(store.getState().loadouts.map((l) => l.name)).toEqual(["Night drive"]));
  });
});
