import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

describe("ports and what they replace", () => {
  it("offers to put back the saves a folder had, only when there are some", async () => {
    const backend = new MockBackend({ simulate: false });
    const list = await backend.ports.installed();
    vi.spyOn(backend.ports, "installed").mockResolvedValue(list.map((p) => (p.id === "larp" ? { ...p, ownSaves: "D:\\larp\\data.hz-before-1" } : p)));
    const uninstall = vi.spyOn(backend.ports, "uninstall");
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/settings"]}><App backend={backend} /></MemoryRouter>);
    await user.click(await screen.findByRole("button", { name: "Uninstall Sample port" }));
    expect(screen.queryByLabelText(/Put back the saves/)).toBeNull();
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    await user.click(screen.getByRole("button", { name: "Uninstall larp" }));
    const dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByLabelText(/Put back the saves/));
    await user.click(within(dialog).getByRole("button", { name: "Uninstall" }));
    await waitFor(() => expect(uninstall).toHaveBeenCalledWith("larp", false, true));
  });

  it("says before a port is added that it takes the place of the player's own launcher", async () => {
    const backend = new MockBackend({ simulate: false });
    await backend.launcher.set("C:\\tools\\own-launcher.exe", "", false);
    render(<MemoryRouter initialEntries={["/settings"]}><App backend={backend} /></MemoryRouter>);
    expect(await screen.findByText(/takes its place/)).toHaveTextContent("own-launcher.exe");
  });
});
