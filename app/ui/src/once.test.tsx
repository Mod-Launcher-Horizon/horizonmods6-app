import type { ReactNode } from "react";
import { MemoryRouter } from "react-router";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { MockBackend } from "./ipc/mock";
import { Home } from "./screens/Home";
import { Loadouts } from "./screens/Loadouts";
import { Updates } from "./screens/Updates";
import { StoreContext, createAppStore } from "./state/store";

async function shown(screenOf: () => ReactNode) {
  const backend = new MockBackend({ simulate: false });
  const store = createAppStore(backend);
  await store.getState().refresh();
  render(<MemoryRouter><StoreContext.Provider value={{ store, backend }}>{screenOf()}</StoreContext.Provider></MemoryRouter>);
  return { backend, store };
}
/** As a mouse does it: the second click comes before the first has done anything. */
const twice = (el: HTMLElement) => { fireEvent.click(el); fireEvent.click(el); };
const errors = (store: Awaited<ReturnType<typeof shown>>["store"]) => store.getState().toasts.filter((t) => t.kind === "error").map((t) => t.text);

describe("a double click", () => {
  it("duplicates and creates one loadout", async () => {
    const { backend, store } = await shown(() => <Loadouts />);
    const before = store.getState().loadouts.length;
    twice((await screen.findAllByRole("button", { name: /^Duplicate/ }))[0]!);
    await waitFor(() => expect(store.getState().loadouts).toHaveLength(before + 1));
    fireEvent.change(screen.getByLabelText("New loadout name"), { target: { value: "Rainy night" } });
    twice(screen.getByRole("button", { name: "Create" }));
    await waitFor(() => expect(store.getState().loadouts).toHaveLength(before + 2));
    await new Promise((r) => setTimeout(r, 30));
    expect(await backend.loadouts.list()).toHaveLength(before + 2);
    expect(errors(store)).toEqual([]);
  });

  it("still duplicates two different loadouts clicked one after the other", async () => {
    const { backend } = await shown(() => <Loadouts />);
    const before = (await backend.loadouts.list()).length;
    const [one, two] = await screen.findAllByRole("button", { name: /^Duplicate/ });
    fireEvent.click(one!); fireEvent.click(two!);
    await waitFor(async () => expect(await backend.loadouts.list()).toHaveLength(before + 2));
  });

  it("queues one update", async () => {
    const { backend } = await shown(() => <Updates />);
    const apply = vi.spyOn(backend.updates, "applyMod");
    twice((await screen.findAllByRole("button", { name: /^Update (?!all)/ })).find((b) => !(b as HTMLButtonElement).disabled)!);
    await new Promise((r) => setTimeout(r, 30));
    expect(apply).toHaveBeenCalledTimes(1);
  });

  it("starts the game once", async () => {
    const { backend } = await shown(() => <Home />);
    const launch = vi.fn(() => new Promise<void>(() => undefined));
    backend.apply.launch = launch;
    fireEvent.click(await screen.findByRole("radio", { name: "Stock" }));
    twice(screen.getByRole("button", { name: "Launch stock" }));
    expect(launch).toHaveBeenCalledTimes(1);
  });
});
