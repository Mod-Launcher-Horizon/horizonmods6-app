import { MemoryRouter } from "react-router";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { MockBackend } from "./ipc/mock";
import { Updates } from "./screens/Updates";
import { StoreContext, createAppStore } from "./state/store";

/** Every call gets its answer at once, and hands it over when told to. */
function later<A extends unknown[], T>(fn: (...a: A) => Promise<T>) {
  const waiting: (() => void)[] = [];
  return { waiting, fn: async (...a: A) => { const got = await fn(...a); await new Promise<void>((go) => waiting.push(go)); return got; } };
}
const settled = () => new Promise((r) => setTimeout(r, 20));

describe("an answer that was overtaken", () => {
  it("does not replace the list of the loadout switched to last", async () => {
    const backend = new MockBackend({ simulate: false });
    const store = createAppStore(backend);
    await store.getState().refresh();
    const [one, two] = [await backend.loadouts.create("One"), await backend.loadouts.create("Two")];
    const list = later(backend.loadouts.list);
    backend.loadouts.list = list.fn;
    const first = store.getState().activateLoadout(one.id);
    await waitFor(() => expect(list.waiting).toHaveLength(1));
    const second = store.getState().activateLoadout(two.id);
    await waitFor(() => expect(list.waiting).toHaveLength(2));
    list.waiting[1]!(); await second;
    list.waiting[0]!(); await first;
    expect(store.getState().loadouts.find((l) => l.active)?.name).toBe("Two");
  });

  it("does not undo a setting changed, or a launch that began, while a refresh was waiting", async () => {
    const backend = new MockBackend({ simulate: false });
    const store = createAppStore(backend);
    await store.getState().refresh();
    const account = later(backend.account.get);
    backend.account.get = account.fn;
    const before = store.getState().settings!.streamerMode;
    const refresh = store.getState().refresh();
    await waitFor(() => expect(account.waiting).toHaveLength(1));
    await store.getState().updateSettings({ streamerMode: !before });
    await store.getState().launchGame("stock");
    expect(store.getState().launch.phase).toBe("running");
    account.waiting[0]!();
    await refresh;
    expect(store.getState().settings!.streamerMode).toBe(!before);
    expect(store.getState().launch.phase).toBe("running");
  });
});

describe("the policy menu", () => {
  const shown = async () => {
    const backend = new MockBackend({ simulate: false });
    const store = createAppStore(backend);
    await store.getState().refresh();
    render(<MemoryRouter><StoreContext.Provider value={{ store, backend }}><Updates /></StoreContext.Provider></MemoryRouter>);
    return { backend, store, menu: (await screen.findAllByLabelText<HTMLSelectElement>(/^Policy/))[0]! };
  };

  it("keeps what is saved when the choice was not", async () => {
    const { backend, menu } = await shown();
    const was = menu.value;
    backend.updates.setPolicy = async () => { throw new Error("The disk is full."); };
    await userEvent.selectOptions(menu, was === "never" ? "auto" : "never");
    await act(settled);
    expect(menu.value).toBe(was);
  });

  it("takes a mod set to Never out of the number of updates", async () => {
    const { store, menu } = await shown();
    await userEvent.selectOptions(menu, "auto");
    await waitFor(() => expect(menu.value).toBe("auto"));
    const n = store.getState().updatesReady!;
    await userEvent.selectOptions(menu, "never");
    await waitFor(() => expect(store.getState().updatesReady).toBe(n - 1));
  });
});
