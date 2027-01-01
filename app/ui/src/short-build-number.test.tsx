import { cleanup, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { expect, it, vi } from "vitest";
import { App } from "./App";
import { WorksOn } from "./components/WorksOn";
import type { WorkshopVersion } from "./ipc/contract";
import { MockBackend } from "./ipc/mock";
import { madeFor } from "./lib/builds";
import { StoreContext, createAppStore } from "./state/store";

/** A player on game build 1.0.3.0, and a mod whose pack.json says "1.0.3", which the server lists for that build. */
async function setup() {
  const backend = new MockBackend({ onboarded: true, simulate: false });
  const status = await backend.game.status();
  vi.spyOn(backend.game, "status").mockResolvedValue({ ...status, installs: status.installs.map((i) => ({ ...i, build: "1.0.3.0" })) });
  const page = await backend.catalog.search({});
  const mod = { ...page.items[0]!, ident: "zed/short-number", title: "Short Number", builds: ["1.0.3"] };
  const detail = { ...(await backend.catalog.detail(page.items[0]!.ident)), ...mod };
  vi.spyOn(backend.catalog, "search").mockResolvedValue({ ...page, items: [mod], total: 1 });
  vi.spyOn(backend.catalog, "detail").mockResolvedValue(detail);
  return { backend, user: userEvent.setup() };
}

it("reads 1.0.3 and 1.0.3.0 as the same game build, and nothing else", () => {
  expect(madeFor(["1.0.3"], "1.0.3.0") && madeFor(["1.0.1", "1.0.3.0"], "1.0.3") && madeFor(["1.0.3.0"], "1.0.3.0")).toBe(true);
  for (const other of ["1.0.30", "1.0.3.1", "1.0", "1.3", "10.3", "x"]) expect(madeFor([other], "1.0.3.0"), other).toBe(false);
  expect(madeFor([], "1.0.3.0")).toBe(false);
});

it("offers a mod for the player's game build however many numbers its maker wrote", async () => {
  const { backend, user } = await setup();
  render(<MemoryRouter initialEntries={["/discover"]}><App backend={backend} /></MemoryRouter>);
  await user.type(await screen.findByPlaceholderText("Search mods"), "short");
  const tile = (await screen.findByText("Short Number")).closest("article")!;
  expect(within(tile).getByRole("button", { name: "Get" })).toBeEnabled();
  expect(screen.queryByText("Other build")).toBeNull();
  cleanup();

  render(<MemoryRouter initialEntries={["/discover?mod=zed/short-number"]}><App backend={backend} /></MemoryRouter>);
  expect(await screen.findByText("Fits your game")).toBeInTheDocument();
  expect(screen.queryByText(/is made for game build/)).toBeNull();
  cleanup();
});

it("counts it in a bundle, and does not ask its creator to say it works", async () => {
  const { backend } = await setup();
  vi.spyOn(backend.catalog, "bundle").mockResolvedValue({ ...(await backend.catalog.bundle("DUSK23")), idents: ["zed/short-number"] });
  render(<MemoryRouter initialEntries={["/bundle/DUSK23"]}><App backend={backend} /></MemoryRouter>);
  expect(await screen.findByRole("button", { name: "Get 1 mod" })).toBeEnabled();
  cleanup();

  const store = createAppStore(backend);
  store.setState({ game: await backend.game.status() });
  const version: WorkshopVersion = { ...(await backend.catalog.detail("zed/short-number")).versions[0]!, builds: ["1.0.3"], status: "published", note: "", at: "", downloads: 0 };
  render(<StoreContext.Provider value={{ store, backend }}><WorksOn ident="zed/short-number" version={version} onChange={() => {}} /></StoreContext.Provider>);
  expect(screen.getByText("1.0.3")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /also works on/ })).toBeNull();
  cleanup();
});
