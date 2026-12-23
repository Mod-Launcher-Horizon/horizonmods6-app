import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { GamePorts, GamePortsModal } from "./components/GamePorts";
import { MockBackend } from "./ipc/mock";
import { StoreContext, createAppStore } from "./state/store";

function shown(ui: () => React.ReactNode, backend = new MockBackend({ simulate: false })) {
  const store = createAppStore(backend);
  render(<StoreContext.Provider value={{ store, backend }}>{ui()}</StoreContext.Provider>);
  return { backend, user: userEvent.setup() };
}

describe("a port the person installed themselves", () => {
  it("is found and used where it is, instead of being installed a second time", async () => {
    const backend = new MockBackend({ simulate: false });
    const real = await backend.ports.list();
    const p = real.items.find((i) => i.installable)!;
    backend.foundCopies[p.url] = "D:\\Games\\Sample\\Sample.exe";
    vi.spyOn(backend.ports, "list").mockResolvedValue({ ...real, gpu: { nvidia: true, amd: true, names: [] } });
    const { user } = shown(() => <GamePorts />, backend);
    expect(await screen.findByText(/Found your own copy/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: `Use my copy of ${p.name}` }));
    await waitFor(async () => expect((await backend.launcher.get()).exe).toBe("D:\\Games\\Sample\\Sample.exe"));
    await waitFor(() => expect(screen.queryByText(/Found your own copy/)).toBeNull());
  });
});

describe("another core", () => {
  it("is added from its folder under the name its package gives", async () => {
    const backend = new MockBackend({ simulate: false });
    vi.spyOn(backend.system, "pickFolder").mockResolvedValue("D:\\other-core");
    const { user } = shown(() => <GamePorts />, backend);
    await user.click(await screen.findByText("Use another core"));
    await user.click(screen.getByRole("button", { name: "Use the folder of another core" }));
    expect(await screen.findByText(/Other core is installed and set as your launcher/)).toBeInTheDocument();
    expect((await backend.launcher.get()).args).toBe("horizon-core run");
  });
});

describe("PengVIn", () => {
  it("shows the folder its mods go in, once it is installed", async () => {
    const backend = new MockBackend({ simulate: false });
    await backend.ports.useExisting("PengVIn", "https://radicle.network/nodes/iris.radicle.network/rad%3Az2K8fticzSEZb5PF9YDFk2GHY3V3b", "/home/me/PengVIn/current/pengvin");
    const store = createAppStore(backend);
    await store.getState().refresh();
    render(<StoreContext.Provider value={{ store, backend }}><GamePorts /></StoreContext.Provider>);
    expect(await screen.findByText("C:/Games/Steam/steamapps/common/Game/horizon/plugins")).toBeInTheDocument();
  });

  it("says nothing about it when PengVIn is not installed", async () => {
    shown(() => <GamePorts />);
    await screen.findByRole("region", { name: "Installed ports" });
    expect(screen.queryByText(/Mods for PengVIn/)).toBeNull();
  });
});

describe("game ports", () => {
  it("shows the installed ports first, then the ones that can be installed", async () => {
    shown(() => <GamePorts />);
    expect(await screen.findByRole("region", { name: "Installed ports" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Use Sample port" })).toBeInTheDocument();
    expect(await screen.findByRole("region", { name: "Available ports" })).toBeInTheDocument();
  });

  it("lists ports for the detected card first, can show the rest, and only opens the page", async () => {
    const { backend, user } = shown(() => <GamePorts />);
    const open = vi.spyOn(backend.system, "openUrl").mockResolvedValue(undefined);
    expect(await screen.findByText(/Your graphics card: AMD/)).toBeInTheDocument();
    expect(screen.getByText("Port A")).toBeInTheDocument();
    expect(screen.getByText("Port C")).toBeInTheDocument();
    expect(screen.queryByText("Port B")).toBeNull();
    await user.click(screen.getByRole("checkbox", { name: "Show ports for every card" }));
    expect(await screen.findByText("Port B")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Open the repository of Port B" }));
    expect(open).toHaveBeenCalledWith("https://github.com/other/port-b");
  });

  it("shows every port when the card is not recognised", async () => {
    const backend = new MockBackend({ simulate: false });
    const real = await backend.ports.list();
    vi.spyOn(backend.ports, "list").mockResolvedValue({ ...real, gpu: { nvidia: false, amd: false, names: [] } });
    shown(() => <GamePorts />, backend);
    expect(await screen.findByText(/could not be recognised/)).toBeInTheDocument();
    expect(screen.getByText("Port B")).toBeInTheDocument();
  });

  it("offers Follow updates only where the host can be checked", async () => {
    const { user } = shown(() => <GamePorts />);
    expect(await screen.findByRole("button", { name: "Follow updates of Port A" })).toBeInTheDocument();
    await user.click(screen.getByRole("checkbox", { name: "Show ports for every card" }));
    expect(screen.queryByRole("button", { name: /Follow updates of larp/ })).toBeNull();
    expect(await screen.findByRole("button", { name: "Open the repository of larp" })).toHaveTextContent("Open page");
  });

  it("an installed port is marked, and installing another leaves the first in the list", async () => {
    const { backend, user } = shown(() => <GamePorts />);
    await user.click(await screen.findByRole("button", { name: "Install Port A" }));
    await user.click(await screen.findByRole("button", { name: "Install" }));
    await waitFor(async () => expect((await backend.ports.installed()).map((p) => p.name)).toEqual(expect.arrayContaining(["larp", "Sample port", "Port A"])));
    expect(await screen.findByRole("button", { name: "Use larp" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Install Port A" })).toHaveTextContent("Reinstall");
  });

  it("shows an installing window while a port installs and removes it afterwards", async () => {
    const { backend, user } = shown(() => <GamePorts />);
    let finish: () => void = () => undefined;
    const real = backend.ports.install.bind(backend.ports);
    vi.spyOn(backend.ports, "install").mockImplementation(async (...a) => { await new Promise<void>((r) => { finish = r; }); return real(...a); });
    await user.click(await screen.findByRole("button", { name: "Install Port A" }));
    await user.click(await screen.findByRole("button", { name: "Install" }));
    expect(await screen.findByRole("dialog", { name: "Installing Port A" })).toBeInTheDocument();
    finish();
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Installing Port A" })).toBeNull());
  });

  it("can be closed without choosing", async () => {
    const onClose = vi.fn();
    const { user } = shown(() => <GamePortsModal onClose={onClose} />);
    const buttons = await screen.findAllByRole("button", { name: "Close" });
    await user.click(buttons[buttons.length - 1]!);
    expect(onClose).toHaveBeenCalled();
  });
});
