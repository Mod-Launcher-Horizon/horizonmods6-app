import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

beforeEach(() => localStorage.setItem("hz.tour", "1"));
const refused = () => new Error("The library is busy.");

it("a list that could not be read is not called empty, and can be asked for again", async () => {
  const backend = new MockBackend({ simulate: false });
  const installed = vi.spyOn(backend.ports, "installed").mockRejectedValue(refused());
  const list = vi.spyOn(backend.ports, "list").mockRejectedValue(refused());
  const saves = vi.spyOn(backend.saves, "get").mockRejectedValue(refused());
  render(<MemoryRouter initialEntries={["/settings"]}><App backend={backend} /></MemoryRouter>);
  expect(await screen.findByText(/Could not read which ports are installed/)).toBeInTheDocument();
  expect(screen.queryByText(/No port is installed yet/)).toBeNull();
  expect(screen.getByText(/Could not read the list of ports/)).toBeInTheDocument();
  expect(screen.getByText(/Could not read how your saves are kept/)).toBeInTheDocument();
  for (const spy of [installed, list, saves]) spy.mockRestore();
  const again = (words: RegExp) => fireEvent.click(within(screen.getByText(words)).getByRole("button", { name: "Try again" }));
  again(/which ports are installed/);
  again(/the list of ports/);
  again(/how your saves are kept/);
  await waitFor(() => expect(screen.queryByText(/Could not read/)).toBeNull());
  expect(screen.getByRole("region", { name: "Installed ports" })).toBeInTheDocument();
  expect(screen.getByRole("region", { name: "Available ports" })).toBeInTheDocument();
  expect(screen.getByText("Save snapshots")).toBeInTheDocument();
});
