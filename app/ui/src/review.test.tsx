import { act as flush, cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { Installing } from "./components/Installing";
import { Segmented } from "./components/ui";
import type { Clash } from "./ipc/contract";
import { MockBackend } from "./ipc/mock";
import { isSettled, settle } from "./lib/settled";
import { installsNothing, rulesFromLayout, slug } from "./screens/Workshop";
import { createAppStore, StoreContext } from "./state/store";

const setup = (path: string, backend = new MockBackend({ simulate: false })) => {
  const user = userEvent.setup();
  render(<MemoryRouter initialEntries={[path]}><App backend={backend} /></MemoryRouter>);
  return { backend, user };
};
beforeEach(() => localStorage.setItem("hz.tour", "1"));
afterEach(() => { cleanup(); localStorage.clear(); });

describe("clashes the person has decided on", () => {
  const c = (extra: Partial<Clash> = {}): Clash => ({ kind: "file", idents: ["a", "b"], files: ["f"], winner: "b", explanation: "", ...extra });
  it("stay quiet until the winner or the mods change, and only for file clashes", () => {
    const s = settle(c(), [], true);
    expect(isSettled(c(), s)).toBe(true);
    expect(isSettled(c({ idents: ["b", "a"] }), s)).toBe(true);
    expect(isSettled(c({ winner: "a" }), s)).toBe(false);
    expect(isSettled(c({ idents: ["a", "b", "x"] }), s)).toBe(false);
    expect(isSettled(c({ kind: "declared", winner: null }), settle(c({ kind: "declared", winner: null }), [], true))).toBe(false);
    expect(settle(c(), s, false)).toEqual([]);
  });

  it("are no longer counted, and every other mod of the clash can be made the winner", async () => {
    const backend = new MockBackend({ simulate: false });
    const [one, two, three] = (await backend.library.list()).filter((m) => m.enabled);
    const state = await backend.sequence.get();
    vi.spyOn(backend.sequence, "get").mockResolvedValue({ ...state, locked: [], clashes: [{ kind: "file", idents: [one!.ident, two!.ident, three!.ident], files: ["horizon/f"], winner: three!.ident, explanation: "They meet." }] });
    const { user } = setup("/sequence", backend);
    const side = within(await screen.findByRole("complementary", { name: "Clashes" }));
    expect(await side.findByRole("button", { name: `Let ${one!.title} win` })).toBeInTheDocument();
    expect(side.getByRole("button", { name: `Let ${two!.title} win` })).toBeInTheDocument();
    expect(screen.getByText(/1 clash$/)).toBeInTheDocument();
    await user.click(side.getByRole("button", { name: `Keep ${three!.title}` }));
    expect(await side.findByText("Decided")).toBeInTheDocument();
    expect(screen.getByText(/0 clashes$/)).toBeInTheDocument();
  });
});

describe("packs that would install nothing", () => {
  it("are recognised, and rules can be made from the folder's layout", () => {
    expect(installsNothing({ class: "asset", place: [] })).toBe(true);
    expect(installsNothing({ class: "asset", place: [{ src: "a/", dest: "game:/horizon/a/" }] })).toBe(false);
    expect(installsNothing({ class: "bundle" })).toBe(false);
    expect(rulesFromLayout(["horizon/a.cfg", "tex/x.dds", "tex/y.dds", "one.cfg", "pack.json", "README.md", "shots/a.png"], new Set(["one.cfg"]), ["shots/a.png"]))
      .toEqual([{ src: "horizon/", dest: "game:/horizon/" }, { src: "tex/", dest: "game:/horizon/tex/" }]);
  });

  it("cannot go on to publishing until the files have a place", async () => {
    const backend = new MockBackend({ simulate: false });
    const scan = await backend.workshop.scanFolder("C:/mods/t");
    vi.spyOn(backend.workshop, "scanFolder").mockResolvedValue({ ...scan, files: ["tex/a.dds"], images: [], draft: { ...(scan.draft as object), class: "asset", place: [], entry: [] } });
    const { user } = setup("/workshop", backend);
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("button", { name: "Choose folder" }));
    await user.click(await screen.findByRole("button", { name: "Continue" }));
    expect(await screen.findByText("This pack would install nothing.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Continue" })).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "Install the files as they lie in the folder" }));
    expect(await screen.findByText("Manifest is valid.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Continue" })).toBeEnabled();
  });
});

describe("Workshop", () => {
  it("makes a readable name from accented letters", () => {
    expect(slug("Zażółć Łódź")).toBe("zazolc-lodz");
    expect(slug("Café Straße")).toBe("cafe-strasse");
  });

  it("keeps the step, the built pack, the screenshots and the changelog when another screen is opened", async () => {
    const { user } = setup("/workshop");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("button", { name: "Choose folder" }));
    await user.click(await screen.findByRole("button", { name: /screenshots\/coast\.png/ }));
    await user.click(screen.getByRole("button", { name: "Continue" }));
    await screen.findByText("Manifest is valid.");
    await user.click(screen.getByRole("button", { name: "Continue" }));
    await user.click(await screen.findByRole("button", { name: "Build pack" }));
    await user.type(await screen.findByLabelText("Changelog"), "First cut");
    await user.click(screen.getByRole("link", { name: "Garage" }));
    await user.click(await screen.findByRole("link", { name: "Workshop" }));
    expect(await screen.findByLabelText("Changelog")).toHaveValue("First cut");
    expect(screen.getByText(/Built · /)).toBeInTheDocument();
    await user.click(screen.getAllByRole("button", { name: "Back" }).at(-1)!);
    await user.click(screen.getAllByRole("button", { name: "Back" }).at(-1)!);
    expect(await screen.findByRole("button", { name: /screenshots\/coast\.png/ })).toHaveAttribute("aria-pressed", "true");
  });

  it("does not send the page text again with a version, so a change that waits for a moderator stays", async () => {
    const { backend, user } = setup("/workshop");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    const card = within(await screen.findByRole("region", { name: "Mod page text" }));
    const box = card.getByRole("textbox", { name: "Text of the mod page" });
    await user.clear(box);
    await user.type(box, "A brand new text.");
    await user.click(card.getByRole("button", { name: "Send for review" }));
    await card.findByText(/waiting for a moderator/);
    const again = vi.spyOn(backend.workshop, "setDescription");
    const out = vi.spyOn(backend.workshop, "publishFromRepo");
    await user.click(screen.getByRole("button", { name: "Choose folder" }));
    await user.click(await screen.findByRole("button", { name: "Continue" }));
    expect(await screen.findByLabelText("About this mod")).toHaveValue("A brand new text.");
    await user.click(screen.getByRole("button", { name: "Continue" }));
    await user.click(await screen.findByRole("button", { name: "Build pack" }));
    await user.type(await screen.findByLabelText("Changelog"), "First cut");
    const path = await screen.findByRole("textbox", { name: "Path of the pack in your repository" });
    await user.clear(path);
    await user.type(path, "packs/tide-lines-0.3.0.hzpack");
    await user.click(screen.getByRole("button", { name: "Publish from repository" }));
    await waitFor(() => expect(out).toHaveBeenCalled());
    expect(again).not.toHaveBeenCalled();
    expect((await backend.workshop.projects())[0]!.pendingDescription).toBe("A brand new text.");
  });
});

describe("small controls", () => {
  it("moves through a segmented choice with the arrow keys", async () => {
    const pick = vi.fn();
    const user = userEvent.setup();
    render(<Segmented label="Size" value="b" onChange={pick} options={[{ id: "a", label: "A" }, { id: "b", label: "B" }, { id: "c", label: "C" }]} />);
    await user.tab();
    expect(screen.getByRole("radio", { name: "B" })).toHaveFocus();
    await user.keyboard("{ArrowRight}");
    expect(pick).toHaveBeenLastCalledWith("c");
    await user.keyboard("{Home}");
    expect(pick).toHaveBeenLastCalledWith("a");
  });

  it("names the page in the window title", async () => {
    const { user } = setup("/garage");
    await screen.findByRole("heading", { name: "Garage" });
    expect(document.title).toBe("Garage · HorizonMods");
    await user.click(screen.getByRole("link", { name: "Workshop" }));
    await waitFor(() => expect(document.title).toBe("Workshop · HorizonMods"));
  });

  it("offers to switch a downloaded mod on where its message appears", async () => {
    const backend = new MockBackend({ simulate: false });
    const store = createAppStore(backend);
    await store.getState().refresh();
    const off = (await backend.library.list()).find((m) => !m.enabled)!;
    const base = { id: "t9", ident: off.ident, rev: off.rev, bytesDone: 1, bytesTotal: 1, bytesPerSec: 0, error: null };
    backend.emit("transfers", [{ ...base, state: "active" } as never]);
    backend.emit("transfers", [{ ...base, state: "done" } as never]);
    await waitFor(() => expect(store.getState().toasts.at(-1)?.action?.label).toBe("Turn on"));
    store.getState().toasts.at(-1)!.action!.run();
    await waitFor(async () => expect((await backend.library.list()).find((m) => m.ident === off.ident)!.enabled).toBe(true));
  });

  it("shows how far a port download is and lets the person stop it", async () => {
    const backend = new MockBackend({ simulate: false });
    const stop = vi.spyOn(backend.ports, "cancel");
    const user = userEvent.setup();
    render(<StoreContext.Provider value={{ store: createAppStore(backend), backend }}><Installing name="Port A" what="download" /></StoreContext.Provider>);
    flush(() => backend.emit("portInstall", { done: 25, total: 100 }));
    expect(screen.getByRole("progressbar")).toHaveAttribute("value", "25");
    await user.click(screen.getByRole("button", { name: "Stop" }));
    expect(stop).toHaveBeenCalled();
    flush(() => backend.emit("portInstall", { done: 100, total: 100 }));
    expect(screen.queryByRole("button", { name: /Stop/ })).toBeNull(); // the file is here: too late to stop
  });
});
