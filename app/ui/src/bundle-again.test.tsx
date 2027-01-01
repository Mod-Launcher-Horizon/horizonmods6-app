import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

const NO_NET = "The HorizonMods server could not be reached.";
const failing = (online: boolean) => {
  const backend = new MockBackend({ simulate: false, online });
  const ask = vi.spyOn(backend.catalog, "bundle").mockRejectedValueOnce(new Error(NO_NET));
  render(<MemoryRouter initialEntries={["/bundle/DUSK23"]}><App backend={backend} /></MemoryRouter>);
  return { backend, ask };
};

it("a bundle opened without a connection comes when the connection is back", async () => {
  const { backend, ask } = failing(false);
  expect(await screen.findByText(NO_NET)).toBeInTheDocument();
  act(() => backend.setOnline(true));
  expect(await screen.findByRole("heading", { name: "Night Drive" })).toBeInTheDocument();
  // one that is open is left as it is when the connection goes and comes
  act(() => backend.setOnline(false));
  act(() => backend.setOnline(true));
  expect(screen.getByRole("heading", { name: "Night Drive" })).toBeInTheDocument();
  expect(ask).toHaveBeenCalledTimes(2);
});

it("a bundle that could not be opened can be asked for again", async () => {
  const { ask } = failing(true); // the server itself did not answer
  await userEvent.click(await screen.findByRole("button", { name: "Try again" }));
  expect(await screen.findByRole("heading", { name: "Night Drive" })).toBeInTheDocument();
  await waitFor(() => expect(ask).toHaveBeenCalledTimes(2));
});
