import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

const open = async () => {
  localStorage.setItem("hz.tour", "1");
  const backend = new MockBackend({ simulate: false });
  const list = backend.library.list.bind(backend.library);
  // a program nobody reviewed, switched on by the person and never asked about in this version
  vi.spyOn(backend.library, "list").mockImplementation(async () => (await list()).map((m) => (m.ident === "marlow/low-tide-traffic" ? { ...m, enabled: true, nativeCode: true, review: "unreviewed" as const } : m)));
  const setEnabled = vi.spyOn(backend.library, "setEnabled");
  const activate = vi.spyOn(backend.loadouts, "activate");
  render(<MemoryRouter initialEntries={["/loadouts"]}><App backend={backend} /></MemoryRouter>);
  return { activate, setEnabled, button: await screen.findByRole("button", { name: "Activate Clean Screens" }), list: backend.library.list };
};

it("a loadout that could not be switched to asks nothing about the mods that are on", async () => {
  const { activate, setEnabled, button, list } = await open();
  activate.mockRejectedValue(new Error("Close the game before changing mods."));
  const before = vi.mocked(list).mock.calls.length;
  await userEvent.click(button);
  expect(await screen.findByText("Close the game before changing mods.")).toBeInTheDocument();
  await waitFor(() => expect(vi.mocked(list).mock.calls.length).toBeGreaterThan(before));
  await new Promise((r) => setTimeout(r, 50));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(setEnabled).not.toHaveBeenCalled();
});

it("one that was switched to still asks", async () => {
  const { button } = await open();
  await userEvent.click(button);
  expect(await screen.findByRole("dialog", { name: "Keep Low Tide Traffic on?" })).toHaveTextContent("This loadout has it on.");
});
