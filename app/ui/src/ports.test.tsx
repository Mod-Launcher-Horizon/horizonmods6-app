import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { LoaderPicker } from "./components/LoaderPicker";
import { PortUpdates } from "./components/PortUpdates";
import { MockBackend } from "./ipc/mock";
import { StoreContext, createAppStore } from "./state/store";

function mounted(ui: (backend: MockBackend) => React.ReactNode) {
  const backend = new MockBackend({ simulate: false });
  vi.spyOn(backend.catalog, "search").mockResolvedValue({ items: [], total: 0, facets: { class: [], topic: [] } });
  const store = createAppStore(backend);
  render(<StoreContext.Provider value={{ store, backend }}>{ui(backend)}</StoreContext.Provider>);
  return { backend, user: userEvent.setup() };
}

describe("following ports", () => {
  it("follows a port from the list and stops again", async () => {
    const { backend, user } = mounted(() => <LoaderPicker onClose={vi.fn()} />);
    await user.click(await screen.findByRole("button", { name: "Follow updates of Port A" }));
    await waitFor(async () => expect((await backend.ports.followed()).map((f) => f.name)).toEqual(["Port A"]));
    await user.click(await screen.findByRole("button", { name: "Stop following Port A" }));
    await waitFor(async () => expect(await backend.ports.followed()).toEqual([]));
  });
});

describe("installing a port", () => {
  it("offers Install where the host allows it, asks first, then sets the launcher", async () => {
    const { backend, user } = mounted(() => <LoaderPicker onClose={vi.fn()} />);
    expect(await screen.findByRole("button", { name: "Install Port A" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Install Port B" })).toBeNull();
    const install = vi.spyOn(backend.ports, "install");
    await user.click(screen.getByRole("button", { name: "Install Port A" }));
    const dialog = await screen.findByRole("dialog", { name: "Install Port A?" });
    expect(dialog).toHaveTextContent(/port-1\.0-windows\.zip \(120 MB, release v1\)/);
    expect(dialog).toHaveTextContent(/checked against its published checksum/);
    expect(install).not.toHaveBeenCalled();
    await user.click(within(dialog).getByRole("button", { name: "Install" }));
    await waitFor(() => expect(install).toHaveBeenCalledWith("Port A", "https://github.com/someone/port-a", false));
    await waitFor(async () => expect((await backend.launcher.get()).exe).toMatch(/port-a.*port\.exe$/));
    expect((await backend.ports.followed()).map((x) => x.name)).toEqual(["Port A"]);
    expect(await screen.findByText(/Installed · your launcher/)).toBeInTheDocument();
  });

  it("warns when the release has no checksum and installs without touching the launcher when the start program is unclear", async () => {
    const { backend, user } = mounted(() => <LoaderPicker onClose={vi.fn()} />);
    await user.click(await screen.findByRole("checkbox", { name: "Show ports for every card" }));
    const install = vi.spyOn(backend.ports, "install");
    await user.click(await screen.findByRole("button", { name: "Install Port C" }));
    const dialog = await screen.findByRole("dialog", { name: "Install Port C?" });
    expect(dialog).toHaveTextContent(/no checksum/);
    await user.click(within(dialog).getByRole("button", { name: "Install without a check" }));
    await waitFor(() => expect(install).toHaveBeenCalledWith("Port C", "https://codeberg.org/third/port-c", true));
    expect(await screen.findByText(/could not tell which program starts it/)).toBeInTheDocument();
    expect((await backend.launcher.get()).exe).toBe("");
  });

  it("does nothing when the question is closed", async () => {
    const { backend, user } = mounted(() => <LoaderPicker onClose={vi.fn()} />);
    const install = vi.spyOn(backend.ports, "install");
    await user.click(await screen.findByRole("button", { name: "Install Port A" }));
    await user.click(await screen.findByRole("button", { name: "Cancel" }));
    expect(install).not.toHaveBeenCalled();
  });
});

describe("Port update is ready", () => {
  const updates = [{ name: "Port A", url: "https://github.com/someone/port-a", installable: false }];

  it("names the port, opens its repository and marks it as updated", async () => {
    const onClose = vi.fn();
    const { backend, user } = mounted(() => <PortUpdates updates={updates} onClose={onClose} />);
    const open = vi.spyOn(backend.system, "openUrl").mockResolvedValue(undefined);
    const marked = vi.spyOn(backend.ports, "markUpdated");
    expect(screen.getByRole("dialog", { name: "Port update is ready" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Open the repository of Port A" }));
    expect(open).toHaveBeenCalledWith("https://github.com/someone/port-a");
    await user.click(screen.getByRole("button", { name: "Mark Port A as updated" }));
    await waitFor(() => expect(marked).toHaveBeenCalledWith("https://github.com/someone/port-a"));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });

  it("offers Install update only for a port that has a recipe", async () => {
    const { backend, user } = mounted(() => <PortUpdates updates={[{ ...updates[0]!, installable: true }]} onClose={vi.fn()} />);
    const install = vi.spyOn(backend.ports, "install");
    await user.click(screen.getByRole("button", { name: "Install the update of Port A" }));
    await waitFor(() => expect(install).toHaveBeenCalled());
  });

  it("can be put off with Later without marking anything", async () => {
    const onClose = vi.fn();
    const { backend, user } = mounted(() => <PortUpdates updates={updates} onClose={onClose} />);
    const marked = vi.spyOn(backend.ports, "markUpdated");
    await user.click(screen.getByRole("button", { name: "Later" }));
    expect(onClose).toHaveBeenCalled();
    expect(marked).not.toHaveBeenCalled();
  });
});
