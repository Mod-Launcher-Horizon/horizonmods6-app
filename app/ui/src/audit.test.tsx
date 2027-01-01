import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter, useNavigate } from "react-router";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { CheckFile } from "./components/CheckFile";
import { GamePorts } from "./components/GamePorts";
import { PortUpdates } from "./components/PortUpdates";
import { MockBackend } from "./ipc/mock";
import { formatBytes } from "./lib/status";
import { fileName } from "./screens/Loadouts";
import { StoreContext, createAppStore } from "./state/store";

afterEach(() => { localStorage.clear(); vi.restoreAllMocks(); });

let go: (to: string) => void = () => undefined;
function Go() { go = useNavigate(); return null; }
function app(path: string) {
  const backend = new MockBackend({ onboarded: true, simulate: false });
  render(<MemoryRouter initialEntries={[path]}><Go /><App backend={backend} /></MemoryRouter>);
  return { backend, user: userEvent.setup() };
}
function part(ui: React.ReactNode) {
  const backend = new MockBackend({ simulate: false });
  const store = createAppStore(backend);
  render(<StoreContext.Provider value={{ store, backend }}>{ui}</StoreContext.Provider>);
  return { backend, store, user: userEvent.setup() };
}

describe("messages", () => {
  it("keeps every message that stays until closed, and only the last few passing ones", () => {
    const { store } = part(null);
    for (let n = 0; n < 6; n++) store.getState().toast("error", `notice ${n}`, true);
    for (let n = 0; n < 6; n++) store.getState().toast("info", `passing ${n}`);
    const texts = store.getState().toasts.map((t) => t.text);
    expect(texts.filter((t) => t.startsWith("notice"))).toHaveLength(6);
    expect(texts.filter((t) => t.startsWith("passing"))).toEqual(["passing 2", "passing 3", "passing 4", "passing 5"]);
  });

  it("does not show a stalled download as 1 kB", () => {
    expect(formatBytes(0)).toBe("0 kB");
    expect(formatBytes(10)).toBe("1 kB");
    expect([999_499, 999_500, 999_949_999, 999_950_000].map(formatBytes)).toEqual(["999 kB", "1.0 MB", "999.9 MB", "1.0 GB"]);
  });
});

describe("Workshop and a hand-written pack.json", () => {
  it("reports lists that are not lists instead of breaking the screen", async () => {
    const { backend, user } = app("/workshop");
    const scan = await backend.workshop.scanFolder("C:/mods/tide-lines");
    const draft = { ...(scan.draft as object), topics: "lighting", target: { builds: "x" }, needs: { a: 1 }, place: "all", credits: "me", requires: { ports: "port-a" } };
    vi.spyOn(backend.system, "pickFolder").mockResolvedValue("C:/mods/odd-lists");
    vi.spyOn(backend.workshop, "scanFolder").mockResolvedValue({ ...scan, draft });
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("button", { name: "Choose folder" }));
    expect(await screen.findByText("3 files found")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: /Details/ }));
    const author = await screen.findByRole("textbox", { name: "Author" });
    await user.type(author, "Z");
    expect(author).toHaveValue("Z");
  });
});

describe("Mod page text", () => {
  const waiting = async (backend: MockBackend, description?: string) => {
    const now = await backend.workshop.projects();
    vi.spyOn(backend.workshop, "projects").mockResolvedValue(now.map((p, i) => (i === 0 ? { ...p, pendingDescription: "New text", ...(description === undefined ? {} : { description }) } : p)));
    vi.spyOn(backend.catalog, "detail").mockRejectedValue(new Error("This mod is hidden."));
    return vi.spyOn(backend.workshop, "setDescription");
  };

  it("goes back to the approved text of a hidden mod, not to an empty one", async () => {
    const { backend, user } = app("/workshop");
    const set = await waiting(backend, "The approved text");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("tab", { name: /^Page text/ }));
    await user.click(await screen.findByRole("button", { name: "Withdraw change" }));
    await waitFor(() => expect(set).toHaveBeenCalledWith(expect.any(String), "The approved text"));
  });

  it("does not offer to withdraw while the approved text is not known", async () => {
    const { backend, user } = app("/workshop");
    await waiting(backend);
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("tab", { name: /^Page text/ }));
    expect(await screen.findByRole("button", { name: "Withdraw change" })).toBeDisabled();
  });
});

describe("Discover links", () => {
  it("opens the same mod again after it was closed", async () => {
    const { user } = app("/");
    await screen.findByRole("heading", { level: 1 });
    const first = (await new MockBackend().catalog.discover()).sections[0]!.items[0]!.ident;
    for (let n = 0; n < 2; n++) {
      act(() => go(`/discover?mod=${first}`));
      const dialog = await screen.findByRole("dialog", { name: "Mod details" });
      await user.click(within(dialog).getByRole("button", { name: "Close" }));
      await waitFor(() => expect(screen.queryByRole("dialog", { name: "Mod details" })).toBeNull());
    }
  });
});

describe("Check a file", () => {
  it("does not take another file while the antivirus still looks at this one", async () => {
    const { backend, user } = part(<CheckFile onClose={() => undefined} />);
    vi.spyOn(backend.system, "pickFile").mockResolvedValue("C:/a.zip");
    let end: (r: { clean: boolean; detail: string }) => void = () => undefined;
    vi.spyOn(backend.system, "defenderScan").mockReturnValue(new Promise((r) => { end = r; }));
    await user.click(screen.getByRole("button", { name: "Choose a file" }));
    await user.click(await screen.findByRole("button", { name: "Scan with Windows Defender" }));
    expect(screen.getByRole("button", { name: "Choose another file" })).toBeDisabled();
    act(() => end({ clean: true, detail: "Nothing found" }));
    expect(await screen.findByText("Nothing found")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Choose another file" })).toBeEnabled();
  });

  it("says why the file window could not be opened", async () => {
    const { backend, user } = part(<CheckFile onClose={() => undefined} />);
    vi.spyOn(backend.system, "pickFile").mockRejectedValue(new Error("No file window"));
    await user.click(screen.getByRole("button", { name: "Choose a file" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("No file window");
  });
});

describe("Ports", () => {
  it("keeps the other updates on screen after one is dealt with", async () => {
    const onClose = vi.fn();
    const { user } = part(<PortUpdates onClose={onClose} updates={["a", "b"].map((x) => ({ name: `Port ${x}`, url: `https://github.com/someone/port-${x}`, installable: false }))} />);
    await user.click(screen.getByRole("button", { name: "Mark Port a as updated" }));
    await waitFor(() => expect(screen.queryByText("Port a")).toBeNull());
    expect(onClose).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Mark Port b as updated" }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });

  it("does not say a port is set when the folder window was closed without a choice", async () => {
    const { backend, store, user } = part(<GamePorts />);
    vi.spyOn(backend.ports, "detect").mockResolvedValue(null);
    const pick = vi.spyOn(backend.system, "pickFolder").mockResolvedValue(null);
    await user.click(await screen.findByRole("button", { name: "Choose the folder of my copy of Port A" }));
    await waitFor(() => expect(pick).toHaveBeenCalled());
    await act(async () => { await Promise.resolve(); });
    expect(store.getState().toasts).toEqual([]);
  });
});

describe("Garage", () => {
  it("does not count a mod that was uninstalled in the meantime", async () => {
    const { backend, user } = app("/garage");
    const boxes = await screen.findAllByRole("checkbox", { name: /^Select / });
    await user.click(boxes[0]!);
    await user.click(boxes[1]!);
    expect(screen.getByText("2 selected")).toBeInTheDocument();
    const title = boxes[0]!.getAttribute("aria-label")!.replace("Select ", "");
    const left = (await backend.library.list()).filter((m) => m.title !== title);
    vi.spyOn(backend.library, "list").mockResolvedValue(left);
    act(() => (backend as unknown as { emit(e: string, v: unknown): void }).emit("library", null));
    expect(await screen.findByText("1 selected")).toBeInTheDocument();
  });

  it("reads an option again after saving it, and keeps a number that was cleared", async () => {
    const { backend, user } = app("/garage");
    const mod = (await backend.library.list()).find((m) => m.tunables.some((t) => t.kind === "number"))!;
    const set = vi.spyOn(backend.library, "setTunable");
    await user.click(await screen.findByRole("button", { name: new RegExp(mod.title), pressed: false }));
    const number = await screen.findByRole("spinbutton");
    await user.clear(number);
    await user.tab();
    expect(set).not.toHaveBeenCalled();
    expect(number).toHaveValue(Number(mod.tunables.find((t) => t.kind === "number")!.value));
    const list = vi.spyOn(backend.library, "list");
    await user.click(screen.getByRole("switch", { name: mod.tunables.find((t) => t.kind === "toggle")!.label }));
    expect(set).toHaveBeenCalled();
    await waitFor(() => expect(list).toHaveBeenCalled());
  });
});

describe("Loadouts", () => {
  it("makes a usable file name from any loadout name", () => {
    expect(fileName("Drift / night")).toBe("Drift - night");
    expect(fileName("../up")).toBe("-up");
    expect(fileName('a:b*c?"')).toBe("a-b-c--");
    expect(fileName("...")).toBe("loadout");
    expect(fileName("con")).toBe("_con");
    expect(fileName("Zażółć")).toBe("Zażółć");
  });

  it("keeps the typed name when creating failed", async () => {
    const { backend, user } = app("/loadouts");
    vi.spyOn(backend.loadouts, "create").mockRejectedValue(new Error("Disk full"));
    const box = await screen.findByPlaceholderText("New loadout name");
    await user.type(box, "Evening");
    await user.click(screen.getByRole("button", { name: "Create" }));
    expect(await screen.findByText("Disk full")).toBeInTheDocument();
    expect(box).toHaveValue("Evening");
  });
});

describe("Someone's profile", () => {
  it("tells a lost connection from a person who does not exist, and can try again", async () => {
    const { backend, user } = app("/");
    await screen.findByRole("heading", { level: 1 });
    const ask = vi.spyOn(backend.catalog, "creator").mockRejectedValue(new Error("Can't reach the HorizonMods server"));
    act(() => go("/creator/marlow"));
    expect(await screen.findByText("Can't reach the HorizonMods server")).toBeInTheDocument();
    expect(screen.queryByText("No such person")).toBeNull();
    ask.mockRejectedValue(new Error("no such person"));
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByText("No such person")).toBeInTheDocument();
  });
});
