import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

it("does not say there is nothing to check above a strip that counts a mod to check", async () => {
  const backend = new MockBackend({ simulate: false });
  const fine = (await backend.library.list())[0]!;
  const shown = (compat: "unknown" | "compatible") => vi.spyOn(backend.library, "list").mockResolvedValue([{ ...fine, enabled: true, compat, requires: undefined }] as never);
  const order = vi.spyOn(backend.sequence, "get").mockResolvedValue({ order: [fine.ident], clashes: [] } as never);
  shown("unknown"); // the game was updated to a build HorizonMods does not know
  const first = render(<MemoryRouter initialEntries={["/"]}><App backend={backend} /></MemoryRouter>);
  expect(await screen.findByRole("img", { name: "Loadout health: 1 to check" })).toBeInTheDocument();
  expect(screen.queryByText(/nothing to check/)).toBeNull();
  await userEvent.click(screen.getByRole("radio", { name: "Stock" }));
  expect(screen.getByText(/nothing to check/)).toBeInTheDocument(); // stock starts without mods
  first.unmount();
  shown("compatible");
  render(<MemoryRouter initialEntries={["/"]}><App backend={backend} /></MemoryRouter>);
  expect(await screen.findByRole("img", { name: "Loadout health: 1 fine" })).toBeInTheDocument();
  expect(screen.getByText(/nothing to check/)).toBeInTheDocument();
  expect(order).toHaveBeenCalled();
});
