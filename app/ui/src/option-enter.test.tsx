import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

it("a mod's number option is saved with Enter, once", async () => {
  const backend = new MockBackend({ simulate: false });
  const mod = (await backend.library.list()).find((m) => m.tunables.some((t) => t.kind === "number"))!;
  const key = mod.tunables.find((t) => t.kind === "number")!.key;
  const set = vi.spyOn(backend.library, "setTunable");
  render(<MemoryRouter initialEntries={["/garage"]}><App backend={backend} /></MemoryRouter>);
  await userEvent.click(await screen.findByRole("button", { name: new RegExp(mod.title), pressed: false }));
  const box = await screen.findByRole("spinbutton");
  await userEvent.clear(box);
  await userEvent.type(box, "8{Enter}");
  await waitFor(() => expect(set.mock.calls).toEqual([[mod.ident, key, 8]]));
  await waitFor(() => expect(screen.getByRole("spinbutton")).toHaveValue(8));
  await userEvent.tab();
  expect(set).toHaveBeenCalledTimes(1);
});
