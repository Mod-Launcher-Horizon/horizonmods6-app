import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

it("asks before an update that brings code for the first time or replaces a pinned version", async () => {
  const backend = new MockBackend({ simulate: false });
  vi.spyOn(backend.updates, "held").mockResolvedValue([{ ident: "kestrel/neon-pavement", to: "1.3.0", addsCode: true, pinnedRev: "1.2.0" }]);
  const plain = vi.spyOn(backend.updates, "applyMod");
  const yes = vi.spyOn(backend.updates, "applyHeld");
  const user = userEvent.setup();
  render(<MemoryRouter initialEntries={["/updates"]}><App backend={backend} /></MemoryRouter>);
  expect(await screen.findByText(/contains code for the first time/)).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Update neon-pavement" }));
  const dialog = await screen.findByRole("dialog");
  expect(dialog).toHaveTextContent("Updating removes the pin");
  expect(yes).not.toHaveBeenCalled();
  await user.click(within(dialog).getByRole("button", { name: "Unpin and update" }));
  await waitFor(() => expect(yes).toHaveBeenCalledWith("kestrel/neon-pavement"));
  expect(plain).not.toHaveBeenCalled();
});
