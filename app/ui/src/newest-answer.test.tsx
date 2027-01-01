import { MemoryRouter } from "react-router";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";
import { Sequence } from "./screens/Sequence";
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

describe("the load order", () => {
  it("counts both of two quick moves, and is put back when it could not be saved", async () => {
    const backend = new MockBackend({ simulate: false });
    const store = createAppStore(backend);
    await store.getState().refresh();
    const [a, b, ...rest] = store.getState().sequence.order as [string, string, ...string[]];
    const save = later(backend.sequence.set);
    backend.sequence.set = save.fn;
    render(<MemoryRouter><StoreContext.Provider value={{ store, backend }}><Sequence /></StoreContext.Provider></MemoryRouter>);
    const title = store.getState().mods.find((m) => m.ident === a)!.title;
    const down = () => screen.getByRole("button", { name: `Move ${title} down` });
    await userEvent.click(down());
    await userEvent.click(down());
    save.waiting[0]!();
    await waitFor(() => expect(save.waiting).toHaveLength(2));
    save.waiting[1]!();
    await settled();
    const moved = [b, rest[0], a, ...rest.slice(1)];
    expect(store.getState().sequence.order).toEqual(moved);
    expect((await backend.sequence.get()).order).toEqual(moved);
    backend.sequence.set = async () => { throw new Error("no"); };
    await store.getState().setSequence([...moved].reverse() as string[], []);
    expect(store.getState().sequence.order).toEqual(moved);
  });
});

describe("a window that stays open", () => {
  afterEach(() => vi.useRealTimers());
  const open = (backend: MockBackend) => render(<MemoryRouter><App backend={backend} /></MemoryRouter>);

  it("asks for updates again after a few hours, and offers a build put off once only", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const backend = new MockBackend({ simulate: false });
    const first = await backend.updates.check();
    const check = vi.spyOn(backend.updates, "check").mockResolvedValue({ ...first, app: { ...first.app, available: "9.9.9" } });
    open(backend);
    await act(() => vi.advanceTimersByTimeAsync(7000));
    expect(check).toHaveBeenCalledTimes(1);
    act(() => screen.getByRole("button", { name: "Later" }).click());
    await act(() => vi.advanceTimersByTimeAsync(5 * 3600_000));
    expect(check).toHaveBeenCalledTimes(1);
    await act(() => vi.advanceTimersByTimeAsync(2 * 3600_000));
    expect(check).toHaveBeenCalledTimes(2);
    expect(screen.queryByText(/9\.9\.9 is ready/)).toBeNull();
  });

  it("looks at the followed ports again too, and offers each one once", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const backend = new MockBackend({ simulate: false });
    const port = (name: string) => ({ name, url: `https://example.com/${name}`, installable: false });
    const check = vi.spyOn(backend.ports, "check").mockResolvedValueOnce([]).mockResolvedValueOnce([port("PortOne")]).mockResolvedValue([port("PortOne"), port("PortTwo")]);
    open(backend);
    await act(() => vi.advanceTimersByTimeAsync(7000));
    expect(check).toHaveBeenCalledTimes(1);
    await act(() => vi.advanceTimersByTimeAsync(7 * 3600_000));
    expect(check).toHaveBeenCalledTimes(2);
    expect(screen.getByRole("dialog")).toHaveTextContent("PortOne");
    act(() => within(screen.getByRole("dialog")).getByRole("button", { name: "Later" }).click());
    expect(screen.queryByText("PortOne")).toBeNull();
    await act(() => vi.advanceTimersByTimeAsync(7 * 3600_000));
    expect(screen.getByRole("dialog")).toHaveTextContent("PortTwo");
    expect(screen.queryByText("PortOne")).toBeNull();
  });

  it("asks again when the server did not answer at start", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const backend = new MockBackend({ simulate: false });
    const check = vi.spyOn(backend.updates, "check").mockRejectedValueOnce(new Error("offline"));
    open(backend);
    await act(() => vi.advanceTimersByTimeAsync(7000));
    await act(() => vi.advanceTimersByTimeAsync(11 * 60_000));
    expect(check).toHaveBeenCalledTimes(2);
  });
});
