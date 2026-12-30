import { checkPack } from "@horizon/contracts";
import { act as flush, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { Installing } from "./components/Installing";
import { Segmented } from "./components/ui";
import type { Clash } from "./ipc/contract";
import { MockBackend } from "./ipc/mock";
import { isSettled, settle } from "./lib/settled";
import { compareRev } from "./lib/version";
import { MoreFields } from "./components/MoreFields";
import { installsNothing, repoLink, rulesFromLayout, slug, splitRoot } from "./screens/Workshop";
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
    const side = within(await screen.findByRole("complementary", { name: "Conflicts" }));
    expect(await side.findByRole("button", { name: `Let ${one!.title} win` })).toBeInTheDocument();
    expect(side.getByRole("button", { name: `Let ${two!.title} win` })).toBeInTheDocument();
    expect(screen.getByText(/1 conflict$/)).toBeInTheDocument();
    await user.click(side.getByRole("button", { name: `Keep ${three!.title}` }));
    expect(await side.findByText("Decided")).toBeInTheDocument();
    expect(screen.getByText(/0 conflicts$/)).toBeInTheDocument();
  });
});

describe("packs that would install nothing", () => {
  it("are recognised, and rules can be made from the folder's layout", () => {
    expect(installsNothing({ class: "asset", place: [] })).toBe(true);
    expect(installsNothing({ class: "asset", place: [{ src: "a/", dest: "game:/horizon/a/" }] })).toBe(false);
    expect(installsNothing({ class: "bundle" })).toBe(false);
    expect(rulesFromLayout(["horizon/a.cfg", "tex/x.dds", "tex/y.dds", "one.cfg", "pack.json", "README.md", "shots/a.png"], new Set(["one.cfg"]), ["shots/a.png"]))
      .toEqual([{ src: "horizon/a.cfg", dest: "game:/horizon/a.cfg" }, { src: "tex/", dest: "game:/horizon/tex/" }]);
    const files = ["horizon/tex/a.dds", "horizon/tex/b.dds", "horizon/car.cfg"];
    const place = rulesFromLayout(files, new Set());
    expect(place).toEqual([{ src: "horizon/tex/", dest: "game:/horizon/tex/" }, { src: "horizon/car.cfg", dest: "game:/horizon/car.cfg" }]);
    expect(splitRoot([{ src: "horizon/", dest: "game:/horizon/" }, { src: "x/", dest: "game:/horizon/x/" }], files, new Set())).toEqual([...place, { src: "x/", dest: "game:/horizon/x/" }]);
    // the validator takes what the app writes
    const issues = checkPack({ ident: "marlow/one", title: "One", rev: "1.0.0", blurb: "b", credits: [{ who: "marlow", role: "author" }], licence: "MIT", class: "asset", target: { game: "horizon", builds: ["1.0.0.0"] }, place });
    expect(JSON.stringify(issues)).not.toContain("place");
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
    expect(await screen.findByText("pack.json is complete.")).toBeInTheDocument();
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
    await screen.findByText(/pack.json says nothing about the code yet \(see/);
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
    await user.click(await screen.findByRole("tab", { name: "Page text" }));
    const card = within(await screen.findByRole("region", { name: "Mod page text" }));
    const box = card.getByRole("textbox", { name: "Text of the mod page" });
    await user.clear(box);
    await user.type(box, "A brand new text.");
    await user.click(card.getByRole("button", { name: "Send for review" }));
    await card.findByText(/waiting for a moderator/);
    const again = vi.spyOn(backend.workshop, "setDescription");
    const out = vi.spyOn(backend.workshop, "publishFromRepo");
    await user.click(screen.getByRole("tab", { name: "New version" }));
    await user.click(screen.getByRole("button", { name: "Choose folder" }));
    await user.click(await screen.findByRole("button", { name: "Continue" }));
    expect(await screen.findByLabelText("About this mod")).toHaveValue("A brand new text.");
    await user.click(screen.getByRole("button", { name: "Continue" }));
    await user.click(await screen.findByRole("button", { name: "Build pack" }));
    await user.type(await screen.findByLabelText("Changelog"), "First cut");
    const path = await screen.findByRole("textbox", { name: "Path of the pack in your repository" });
    await user.clear(path);
    await user.type(path, "packs/tide-lines-1.6.0.hzpack");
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

describe("what a mod needs", () => {
  const need = async (backend: MockBackend) => {
    const mods = await backend.library.list();
    return { user: mods.find((m) => m.ident === "marlow/low-tide-traffic")!, lib: mods.find((m) => m.ident === "horizon/pulse-runtime")! };
  };
  const list = (backend: MockBackend, change: (m: Awaited<ReturnType<MockBackend["library"]["list"]>>) => typeof m) => {
    const real = backend.library.list.bind(backend.library);
    vi.spyOn(backend.library, "list").mockImplementation(async () => change(await real()));
  };

  it("is switched on with it, in the right order", async () => {
    const backend = new MockBackend({ simulate: false });
    const { user: mod, lib } = await need(backend);
    for (const m of await backend.library.list()) if (m.needs.includes(lib.ident)) await backend.library.setEnabled(m.ident, false);
    await backend.library.setEnabled(lib.ident, false);
    const store = createAppStore(backend);
    await store.getState().refresh();
    const calls = vi.spyOn(backend.library, "setEnabled");
    await store.getState().setEnabled(mod.ident, true);
    expect(calls.mock.calls).toEqual([[lib.ident, true], [mod.ident, true]]);
    expect(store.getState().toasts.at(-1)!.text).toContain(`Also turned on ${lib.title}`);
  });

  it("is shown on Home before the launch is refused, for a missing mod and for a wrong version", async () => {
    const backend = new MockBackend({ simulate: false });
    const { user: mod, lib } = await need(backend);
    list(backend, (m) => m.filter((x) => x.ident !== lib.ident));
    setup("/", backend);
    expect(await screen.findByRole("heading", { name: "Not ready yet" })).toBeInTheDocument();
    expect(screen.getByText(`${mod.title} needs ${lib.ident}, which is not installed.`)).toBeInTheDocument();
    cleanup();
    const b2 = new MockBackend({ simulate: false });
    list(b2, (m) => m.map((x) => (x.ident === mod.ident ? { ...x, needsOther: [{ ident: lib.ident, have: "1.0.0", range: "^2.0.0" }] } : x)));
    setup("/", b2);
    expect(await screen.findByText(`${mod.title} needs ${lib.title} in version ^2.0.0 (1.0.0 is in use).`)).toBeInTheDocument();
  });

  it("is downloaded with it", async () => {
    const backend = new MockBackend({ simulate: false });
    const { lib } = await need(backend);
    list(backend, (m) => m.filter((x) => x.ident !== lib.ident));
    const detail = await backend.catalog.detail("marlow/low-tide-traffic");
    vi.spyOn(backend.catalog, "detail").mockImplementation(async (id) => ({ ...detail, ident: id, needs: id === lib.ident ? [] : [{ ident: lib.ident, range: "^1.0.0" }] }));
    const got = vi.spyOn(backend.catalog, "install").mockResolvedValue({ id: "t", ident: "x", rev: "1.0.0", state: "queued" } as never);
    const store = createAppStore(backend);
    await store.getState().refresh();
    await store.getState().installFromCatalog("ann/new");
    expect(got).not.toHaveBeenCalled();
    expect(store.getState().installAsks[0]?.needs.map((x) => x.ident)).toEqual([lib.ident]);
    store.getState().answerInstall(store.getState().installAsks[0]!.key, true);
    await vi.waitFor(() => expect(store.getState().toasts.at(-1)?.text).toBe("Added to Transfers, with 1 mod it needs"));
    expect(got.mock.calls.map((c) => c[0])).toEqual(["ann/new", lib.ident]);
  });
});

describe("programs nobody reviewed", () => {
  it("are switched on only after a yes, asked once per version", async () => {
    const backend = new MockBackend({ simulate: false });
    const real = backend.library.list.bind(backend.library);
    const off = (await real()).find((m) => !m.enabled)!;
    vi.spyOn(backend.library, "list").mockImplementation(async () => (await real()).map((m) => (m.ident === off.ident ? { ...m, nativeCode: true, review: "unreviewed" as const } : m)));
    const { user } = setup("/garage", backend);
    const on = async () => (await real()).find((m) => m.ident === off.ident)!.enabled;
    await user.click(await screen.findByRole("switch", { name: `${off.title} on` }));
    await user.click(within(await screen.findByRole("dialog", { name: `Turn on ${off.title}?` })).getByRole("button", { name: "Cancel" }));
    expect(await on()).toBe(false);
    await user.click(screen.getByRole("switch", { name: `${off.title} on` }));
    await user.click(within(await screen.findByRole("dialog", { name: `Turn on ${off.title}?` })).getByRole("button", { name: "Turn on" }));
    await waitFor(async () => expect(await on()).toBe(true));
    await user.click(screen.getByRole("switch", { name: `${off.title} on` }));
    await waitFor(async () => expect(await on()).toBe(false));
    await user.click(screen.getByRole("switch", { name: `${off.title} on` }));
    await waitFor(async () => expect(await on()).toBe(true));
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

describe("second review", () => {
  it("orders version numbers like the server", () => {
    const up = ["0.9.9", "1.0.0-alpha", "1.0.0-beta.2", "1.0.0-beta.10", "1.0.0-beta.x", "1.0.0", "1.2.0", "1.10.0"];
    expect([...up].reverse().sort(compareRev)).toEqual(up);
    expect(compareRev("1.0.0+a", "1.0.0+b")).toBe(0);
  });

  it("asks before a copy of the saves is deleted", async () => {
    const backend = new MockBackend({ simulate: false });
    await backend.saves.set("C:/saves", 5);
    await backend.saves.snapshot();
    const { user } = setup("/settings", backend);
    await user.click(await screen.findByRole("button", { name: /^Delete the copy from/ }));
    expect((await backend.saves.get()).snapshots).toHaveLength(1);
    await user.click(screen.getByRole("button", { name: "Yes, delete it" }));
    await waitFor(async () => expect((await backend.saves.get()).snapshots).toHaveLength(0));
  });

  it("refuses a number outside an option's range and says what is allowed", async () => {
    const backend = new MockBackend({ simulate: false });
    const set = vi.spyOn(backend.library, "setTunable");
    const { user } = setup("/garage", backend);
    await user.click((await screen.findAllByRole("button", { pressed: false })).find((b) => b.classList.contains("row-link"))!);
    const box = await screen.findByRole("spinbutton");
    await user.clear(box);
    await user.type(box, "999");
    await user.tab();
    expect(box).toHaveValue(5);
    expect(set).not.toHaveBeenCalled();
    expect(screen.getByText("Intensity takes a number from 0 to 10.")).toBeInTheDocument();
  });

  it("stops a version number the mod already has before the pack is built", async () => {
    const { user } = setup("/workshop");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("button", { name: "Choose folder" }));
    await user.click(await screen.findByRole("button", { name: "Continue" }));
    const rev = await screen.findByLabelText("Version");
    await user.clear(rev);
    await user.type(rev, "1.4.2");
    expect(await screen.findByText("Version 1.4.2 was already sent. Raise the number for a new one.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Continue" })).toBeDisabled();
  });

  it("shows how far the app's own update is and does not start it twice", async () => {
    const backend = new MockBackend({ simulate: false });
    const store = createAppStore(backend);
    let end = () => {};
    const apply = vi.spyOn(backend.updates, "applyApp").mockImplementation(() => new Promise<void>((r) => { end = r; }));
    const run = store.getState().updateApp();
    void store.getState().updateApp();
    backend.emit("appUpdate", { done: 30, total: 60 });
    expect(store.getState().updating).toEqual({ done: 30, total: 60 });
    end();
    await run;
    expect(apply).toHaveBeenCalledTimes(1);
    expect(store.getState().updating).toBeNull();
  });
});

it("a loadout that has an unreviewed program on asks before it stays on", async () => {
  localStorage.clear();
  const backend = new MockBackend({ simulate: false });
  const real = backend.library.list.bind(backend.library);
  const on = (await real()).find((m) => m.enabled && m.needs.length === 0 && m.ident !== "horizon/pulse-runtime")!;
  vi.spyOn(backend.library, "list").mockImplementation(async () => (await real()).map((m) => (m.ident === on.ident ? { ...m, nativeCode: true, review: "unreviewed" as const } : m)));
  const { user } = setup("/loadouts", backend);
  vi.spyOn(backend.loadouts, "activate").mockResolvedValue(undefined as never);
  await user.click((await screen.findAllByRole("button", { name: /^Activate / })).find((b) => !(b as HTMLButtonElement).disabled)!);
  await user.click(within(await screen.findByRole("dialog", { name: `Keep ${on.title} on?` })).getByRole("button", { name: "Cancel" }));
  await waitFor(async () => expect((await real()).find((m) => m.ident === on.ident)!.enabled).toBe(false));
});

describe("third review", () => {
  const openDetails = async (backend: MockBackend, change: (d: Record<string, unknown>) => void) => {
    localStorage.clear();
    // cleared, the first-run tours would start on a slow machine and take the page away from under the test
    localStorage.setItem("hz.tour", "1");
    localStorage.setItem("hz.tour.workshop", "1");
    const scan = backend.workshop.scanFolder.bind(backend.workshop);
    vi.spyOn(backend.workshop, "scanFolder").mockImplementation(async (f) => { const r = await scan(f); const draft = structuredClone(r.draft) as Record<string, unknown>; change(draft); return { ...r, draft } as typeof r; });
    const { user } = setup("/workshop", backend);
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("button", { name: "Choose folder" }));
    await user.click(await screen.findByRole("button", { name: "Continue" }));
    return user;
  };
  const manifest = () => JSON.parse((screen.getByLabelText("pack.json") as HTMLTextAreaElement).value) as Record<string, never>;

  it("a plugin can be described without writing JSON, up to a pack the server's rules accept", async () => {
    const user = await openDetails(new MockBackend({ simulate: false }), (d) => { d.class = "asset"; d.entry = []; d.place = [{ src: "assets/", dest: "game:/horizon/tide/" }]; });
    await user.selectOptions(await screen.findByLabelText("Type"), "plugin");
    await user.click(screen.getByRole("tab", { name: /^Code/ }));
    await user.click(screen.getByRole("checkbox", { name: "plugin/tide.dll" }));
    await user.type(await screen.findByLabelText("Tools"), "MSVC 19");
    await user.type(screen.getByLabelText("Build command"), "cmake --build build");
    await user.click(screen.getByRole("checkbox", { name: "Changes the game's memory" }));
    await user.click(screen.getByRole("checkbox", { name: "Adds its own in-game menu" }));
    await user.click(screen.getByRole("checkbox", { name: /exactly the same file/ }));
    expect(await screen.findByText("pack.json is complete.")).toBeInTheDocument();
    const m = manifest() as unknown as { schema: number; entry: unknown; place: { src: string }[]; features: unknown; source: { repo: string; commit: string; build: { outputs: { file: string }[] } } };
    expect(m.schema).toBe(2);
    expect(m.entry).toEqual([{ file: "plugin/tide.dll", kind: "pulse" }]);
    expect(m.place.map((p) => p.src)).toEqual(["assets/", "plugin/"]);
    expect(m.features).toEqual({ menu: true });
    expect(m.source.repo).toBe("https://github.com/marlow/tide-lines");
    expect(m.source.commit).toMatch(/^[0-9a-f]{40}$/);
    expect(m.source.build.outputs.map((o) => o.file)).toEqual(["plugin/tide.dll"]);
  });

  it("names a rule for files that are not there, and files that no rule installs", async () => {
    const user = await openDetails(new MockBackend({ simulate: false }), (d) => { d.place = [...(d.place as object[]), { src: "nowhere/", dest: "game:/horizon/x/" }]; });
    expect(await screen.findByText("nowhere/")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Continue" })).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "Install it too" }));
    expect((manifest().place as unknown as { src: string }[]).map((p) => p.src)).toContain("assets/");
  });

  it("marks a missing type and says what to type in plain words", async () => {
    const user = await openDetails(new MockBackend({ simulate: false }), (d) => { delete d.class; });
    expect(await screen.findByText("Choose a type.")).toBeInTheDocument();
    await user.clear(screen.getByLabelText("Title"));
    expect(screen.getByLabelText("Title")).toHaveAccessibleDescription("Give the mod a title of up to 60 characters.");
  });

  it("offers to try again when the creator account cannot be loaded", async () => {
    localStorage.clear();
    const backend = new MockBackend({ simulate: false });
    vi.spyOn(backend.workshop, "creatorStatus").mockRejectedValueOnce(new Error("offline"));
    const { user } = setup("/workshop", backend);
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(within(await screen.findByText(/creator account could not be loaded/)).getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(screen.queryByText(/creator account could not be loaded/)).toBeNull());
  });

  it("moves a mod to a typed place", async () => {
    localStorage.clear();
    const backend = new MockBackend({ simulate: false });
    const { user } = setup("/sequence", backend);
    await user.click(await screen.findByRole("button", { name: /^Place 5\. / }));
    const before = (await backend.sequence.get()).order;
    await user.keyboard("{Control>}a{/Control}2{Enter}");
    await waitFor(async () => expect((await backend.sequence.get()).order[1]).toBe(before[4]));
  });

  it("says that mod files stay in the game folder, and picks the save folder right on Home", async () => {
    localStorage.clear();
    const backend = new MockBackend({ simulate: false });
    const status = backend.game.status.bind(backend.game);
    vi.spyOn(backend.game, "status").mockImplementation(async () => ({ ...(await status()), modsPlaced: true }));
    const { user } = setup("/", backend);
    expect(await screen.findByText(/stay there when the game closes/)).toBeInTheDocument();
    await user.click(await screen.findByRole("button", { name: "Choose save folder" }));
    await waitFor(async () => expect((await backend.saves.get()).dir).not.toBe(""));
    expect(screen.queryByText("Your saves are not copied yet.")).toBeNull();
  });
});

it("the preview tabs of the Workshop answer to the arrow keys, and a long list of versions starts short", async () => {
  localStorage.clear();
  const backend = new MockBackend({ simulate: false });
  const list = backend.workshop.projects.bind(backend.workshop);
  vi.spyOn(backend.workshop, "projects").mockImplementation(async () => (await list()).map((p) => ({ ...p, versions: Array.from({ length: 5 }, (_, n) => ({ ...p.versions[0]!, rev: `1.0.${9 - n}` })) })));
  const { user } = setup("/workshop", backend);
  await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
  await user.click(await screen.findByRole("tab", { name: "Versions (5)" }));
  expect(await screen.findByText("1.0.9")).toBeInTheDocument();
  await waitFor(() => expect(screen.queryByText("1.0.5")).toBeNull());
  await user.click(screen.getByRole("button", { name: "Show all 5 versions" }));
  expect(screen.getByText("1.0.5")).toBeInTheDocument();
  await user.click(screen.getByRole("tab", { name: "New version" }));
  await user.click(await screen.findByRole("button", { name: "Choose folder" }));
  await user.click(await screen.findByRole("button", { name: "Continue" }));
  await user.click(await screen.findByRole("tab", { name: "Mod page" }));
  await user.keyboard("{ArrowRight}");
  expect(screen.getByRole("tab", { name: "Discover card" })).toHaveAttribute("aria-selected", "true");
  expect(screen.getByRole("tab", { name: "Discover card" })).toHaveFocus();
});

it("files that came into the folder after the draft was written get the suggestion too", async () => {
  const backend = new MockBackend({ simulate: false });
  const scan = await backend.workshop.scanFolder("C:/mods/t");
  let files = ["horizon/tex/a.dds", "notes.dds"];
  vi.spyOn(backend.workshop, "scanFolder").mockImplementation(async () => ({ ...scan, files, images: [], links: ["elsewhere"], draft: { ...(scan.draft as object), class: "asset", place: [], entry: [] } }));
  const { user } = setup("/workshop", backend);
  await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
  const write = vi.spyOn(localStorage, "setItem");
  const stored = () => JSON.parse(write.mock.calls.filter(([k]) => k.startsWith("hz.draft.")).at(-1)?.[1] ?? "null") as { out: string[]; text: string } | null;
  await user.click(await screen.findByRole("button", { name: "Choose folder" }));
  await waitFor(() => expect(stored()?.out).toEqual([]));
  expect(JSON.parse(stored()!.text).place).toEqual([{ src: "horizon/tex/", dest: "game:/horizon/tex/" }]);
  files = [...files, "passwords.txt", "src/new.cpp", "b.dds"];
  await user.click(screen.getByRole("button", { name: "Choose folder" }));
  await waitFor(() => expect(stored()?.out).toEqual(["passwords.txt", "src/new.cpp"]));
  expect(screen.getByText("elsewhere")).toBeInTheDocument();
  write.mockRestore();
});

it("several mods are uninstalled with one message, and a partial reset is not called a success", async () => {
  const backend = new MockBackend({ simulate: false });
  const store = createAppStore(backend);
  await store.getState().refresh();
  await store.getState().uninstall(...store.getState().mods.filter((m) => !m.enabled).slice(0, 2).map((m) => m.ident));
  expect(store.getState().toasts.map((t) => t.text)).toEqual(["2 mods uninstalled"]);
  vi.spyOn(backend.apply, "resetToStock").mockResolvedValue(["/mnt/games/x"]);
  await store.getState().resetToStock();
  expect(store.getState().toasts.at(-1)).toMatchObject({ kind: "error" });
  expect(store.getState().toasts.at(-1)!.text).toContain("/mnt/games/x");
});

it("repository addresses copied from the browser are understood", () => {
  for (const a of ["github.com/you/mod", "https://github.com/you/mod/tree/main/src", "http://github.com/you/mod", "https://github.com/you/mod.git", "https://github.com/you/mod?tab=readme#top"]) expect(repoLink(a)).toBe("https://github.com/you/mod");
  expect(repoLink("https://gitlab.com/a/b/c/-/tree/main")).toBe("https://gitlab.com/a/b/c");
  expect(repoLink("https://evil.example/you/mod")).toBe("https://evil.example/you/mod");
});

it("a pack.json that cannot be read is never replaced by a button", async () => {
  const backend = new MockBackend({ simulate: false });
  const { user } = setup("/workshop", backend);
  await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
  await user.click(await screen.findByRole("button", { name: "Choose folder" }));
  await user.click(await screen.findByRole("button", { name: "Continue" }));
  const box = (await screen.findByLabelText("pack.json")) as HTMLTextAreaElement;
  fireEvent.change(box, { target: { value: `${box.value},` } });
  expect(await screen.findByText(/Not valid JSON/)).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /^Install (it|them) too$/ })).toBeNull();
});

it("the app opens while the server is slow, and says so when the library cannot be read", async () => {
  const slow = new MockBackend({ simulate: false });
  vi.spyOn(slow.workshop, "projects").mockReturnValue(new Promise(() => undefined));
  setup("/", slow);
  expect((await screen.findAllByRole("button", { name: "Launch with mods" })).length).toBeGreaterThan(0);
  cleanup();
  const broken = new MockBackend({ simulate: false });
  const list = vi.spyOn(broken.library, "list").mockRejectedValueOnce(new Error("disk trouble"));
  const { user } = setup("/", broken);
  expect(await screen.findByText("disk trouble")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Reset to stock" })).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Try again" }));
  expect((await screen.findAllByRole("button", { name: "Launch with mods" })).length).toBeGreaterThan(0);
  expect(list).toHaveBeenCalled();
});

it("Updates tells a failed check from nothing new", async () => {
  const backend = new MockBackend({ simulate: false });
  const check = vi.spyOn(backend.updates, "check").mockRejectedValue(new Error("no network"));
  const { user } = setup("/updates", backend);
  expect(await screen.findByText(/^Could not check for updates/)).toBeInTheDocument();
  expect(screen.queryByText("Checking for updates…")).toBeNull();
  check.mockResolvedValue({ checkedAt: "2026-01-01T00:00:00Z", mods: [], app: { current: "0.1.0", available: null, forced: false, failed: true } });
  await user.click(screen.getByRole("button", { name: "Check now" }));
  expect(await screen.findByText("Your mods are up to date")).toBeInTheDocument();
  expect(screen.queryByText("Everything is up to date")).toBeNull();
});

it("Home says that the game needs something to run it, and keeps the reason a launch failed", async () => {
  const backend = new MockBackend({ simulate: false });
  const status = await backend.game.status();
  vi.spyOn(backend.game, "status").mockResolvedValue({ ...status, installs: status.installs.map((i) => ({ ...i, needsLauncher: true })) });
  vi.spyOn(backend.launcher, "get").mockResolvedValue({ ...(await backend.launcher.get()), exe: "" });
  setup("/", backend);
  expect(await screen.findByText("Not ready yet")).toBeInTheDocument();
  expect(screen.getByText(/Linux needs something to run it/)).toBeInTheDocument();
  flush(() => (backend as unknown as { emit(e: string, p: unknown): void }).emit("launch", { phase: "failed", mode: "modded", message: "It broke.", suspect: null }));
  expect(await screen.findByText("The last launch did not work.")).toBeInTheDocument();
});

it("Escape closes a dialog also after the focus has left it", async () => {
  const { user } = setup("/garage");
  await user.click(await screen.findByRole("button", { name: "Check a file" }));
  const dialog = await screen.findByRole("dialog");
  (document.activeElement as HTMLElement).blur();
  expect(dialog.contains(document.activeElement)).toBe(false);
  await user.keyboard("{Escape}");
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
});

it("offers the folders that just changed as the save folder", async () => {
  const backend = new MockBackend({ simulate: false });
  const set = vi.spyOn(backend.saves, "set");
  const { user } = setup("/", backend);
  await user.click(await screen.findByRole("button", { name: "Find it for me" }));
  await user.click(await screen.findByRole("button", { name: /^Use C:/ }));
  await waitFor(() => expect(set).toHaveBeenCalledWith(expect.stringContaining("Saves"), 5));
});

it("settings, people and other work are filled in without writing pack.json by hand", async () => {
  let json: Record<string, unknown> = { credits: [{ who: "Ann", role: "author" }] };
  const { rerender } = render(<div />);
  const draw = () => rerender(<MoreFields json={json} locked={false} err={() => undefined} onChange={(j) => { json = j; draw(); }} />);
  draw();
  const user = userEvent.setup();
  await user.click(screen.getByRole("button", { name: "Add a setting" }));
  await user.type(screen.getByLabelText("Setting 1: name"), "Fog strength");
  await user.selectOptions(screen.getByLabelText("Setting 1: kind"), "number");
  expect(json.tunables).toEqual([{ key: "fog_strength", label: "Fog strength", kind: "number", default: 0, min: 0, max: 100 }]);
  await user.selectOptions(screen.getByLabelText("Setting 1: kind"), "choice");
  const box = screen.getByLabelText("Setting 1: choices");
  await user.clear(box); await user.type(box, "off, thick"); await user.tab();
  expect(json.tunables).toEqual([{ key: "fog_strength", label: "Fog strength", kind: "choice", choices: ["off", "thick"], default: "off" }]);
  await user.click(screen.getByRole("button", { name: "Remove setting 1" }));
  expect(json).not.toHaveProperty("tunables");
  await user.click(screen.getByRole("button", { name: "Add a person" }));
  await user.type(screen.getByLabelText("Person 1: name"), "Bo");
  expect(json.credits).toEqual([{ who: "Ann", role: "author" }, { who: "Bo", role: "" }]);
  await user.click(screen.getByRole("button", { name: "Add a work" }));
  expect(json.schema).toBe(2);
});
