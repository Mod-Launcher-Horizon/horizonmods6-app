import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { CodeFields } from "./components/CodeFields";
import { MockBackend } from "./ipc/mock";
import { StoreContext, createAppStore } from "./state/store";

beforeEach(() => localStorage.setItem("hz.tour", "1"));
afterEach(() => { cleanup(); localStorage.clear(); });

const toBuild = async (backend: MockBackend) => {
  const user = userEvent.setup();
  render(<MemoryRouter initialEntries={["/workshop"]}><App backend={backend} /></MemoryRouter>);
  await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
  await user.click(await screen.findByRole("button", { name: "Choose folder" }));
  await user.click(await screen.findByRole("button", { name: "Continue" }));
  await screen.findByText(/pack.json says nothing about the code yet \(see/);
  await user.click(screen.getByRole("button", { name: "Continue" }));
  return user;
};
const withFiles = async (backend: MockBackend, added: string[]) => {
  const scan = await backend.workshop.scanFolder("C:/mods/t");
  vi.spyOn(backend.workshop, "scanFolder").mockResolvedValue({ ...scan, files: [...scan.files, ...added] });
};

describe("building a pack", () => {
  it("stops when a file appeared that the creator has not seen, and builds on the next press", async () => {
    const backend = new MockBackend({ simulate: false });
    const user = await toBuild(backend);
    const build = vi.spyOn(backend.workshop, "buildPack");
    await withFiles(backend, ["notes.txt", ".npmrc"]);
    await user.click(await screen.findByRole("button", { name: "Build pack" }));
    expect(await screen.findByText(/New files in the folder/)).toHaveTextContent("New files");
    expect(screen.getByRole("alert")).toHaveTextContent("notes.txt");
    expect(screen.getByRole("alert")).not.toHaveTextContent(".npmrc"); // hidden files start out left off
    expect(build).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Build pack" }));
    expect(await screen.findByText(/Built · /)).toBeInTheDocument();
    expect(build).toHaveBeenCalledOnce();
    expect(build.mock.calls[0]![2]).toContain(".npmrc");
    expect(build.mock.calls[0]![2]).not.toContain("notes.txt"); // seen now, and left ticked
    expect(screen.queryByText(/New files in the folder/)).not.toBeInTheDocument();
  });

  it("does not stop for the pack.json the build writes itself", async () => {
    const backend = new MockBackend({ simulate: false });
    const user = await toBuild(backend);
    await withFiles(backend, ["pack.json"]);
    await user.click(await screen.findByRole("button", { name: "Build pack" }));
    expect(await screen.findByText(/Built · /)).toBeInTheDocument();
  });

  it("stops before it would replace a pack.json the creator changed in another program", async () => {
    const backend = new MockBackend({ simulate: false });
    const scan = await backend.workshop.scanFolder("C:/mods/t");
    const read = vi.spyOn(backend.workshop, "scanFolder").mockResolvedValue({ ...scan, files: [...scan.files, "pack.json"] });
    const user = await toBuild(backend);
    const build = vi.spyOn(backend.workshop, "buildPack");
    const press = async () => user.click(await screen.findByRole("button", { name: "Build pack" }));
    read.mockResolvedValue({ ...scan, files: [...scan.files, "pack.json"], draft: { ...(scan.draft as object), blurb: "Written in my own editor" } });
    await press();
    expect(await screen.findByText(/pack\.json in the folder was changed outside HorizonMods/)).toBeInTheDocument();
    expect(build).not.toHaveBeenCalled();
    await press();
    expect(await screen.findByText(/Built · /)).toBeInTheDocument();
    // what the build wrote, in whatever order the keys come back, is no change
    const wrote = Object.fromEntries(Object.entries(build.mock.calls[0]![1] as object).reverse());
    read.mockResolvedValue({ ...scan, files: [...scan.files, "pack.json"], draft: wrote });
    await press();
    expect(build).toHaveBeenCalledTimes(2);
  });

  it("says that a changelog is too long before anything is sent", async () => {
    const backend = new MockBackend({ simulate: false });
    const user = await toBuild(backend);
    await user.click(await screen.findByRole("button", { name: "Build pack" }));
    const box = await screen.findByLabelText("Changelog");
    await user.click(box);
    await user.paste("x".repeat(2001));
    expect(screen.getByText(/2001\/2000\. Shorten it to publish\./)).toBeInTheDocument();
    for (const b of screen.getAllByRole("button", { name: /^Publish/ })) expect(b).toBeDisabled();
  });
});

describe("a loadout", () => {
  it("can be renamed", async () => {
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/loadouts"]}><App backend={new MockBackend({ simulate: false })} /></MemoryRouter>);
    const [first] = await screen.findAllByRole("button", { name: /^Rename / });
    await user.click(first!);
    const input = screen.getByRole("textbox", { name: /^New name for / });
    await user.clear(input);
    await user.type(input, "Night drive{Enter}");
    expect(await screen.findByText("Night drive")).toBeInTheDocument();
  });
});

describe("a mod from a file", () => {
  it("is said to be switched off, with a button to turn it on", async () => {
    const user = userEvent.setup();
    const backend = new MockBackend({ simulate: false });
    vi.spyOn(backend.system, "pickFile").mockResolvedValue("C:/packs/new.hzpack");
    render(<MemoryRouter initialEntries={["/garage"]}><App backend={backend} /></MemoryRouter>);
    await user.click(await screen.findByRole("button", { name: /from file/i }));
    expect(await screen.findByText(/installed from file\. It is switched off\./)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Turn on" })).toBeInTheDocument();
  });
});

describe("a folder made for another mod", () => {
  it("is named before the build changes its identifier", async () => {
    const backend = new MockBackend({ simulate: false });
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/workshop"]}><App backend={backend} /></MemoryRouter>);
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    const scan = await backend.workshop.scanFolder("C:/mods/t");
    vi.spyOn(backend.workshop, "scanFolder").mockResolvedValue({ ...scan, draft: { ...(scan.draft as object), ident: "someone/else" } });
    await user.click(await screen.findByRole("button", { name: "Choose folder" }));
    expect(await screen.findByText(/is for another mod/)).toBeInTheDocument();
    expect(screen.getByText("someone/else")).toBeInTheDocument();
  });
});

describe("code without published source", () => {
  it("can be kept private, and published again", async () => {
    const onChange = vi.fn();
    const backend = new MockBackend({ simulate: false });
    const store = createAppStore(backend);
    const json = { class: "plugin", schema: 2, entry: [{ file: "a.dll", kind: "pulse" }], source: { repo: "https://github.com/a/b" } };
    const show = (j: Record<string, unknown>) => (
      <StoreContext.Provider value={{ store, backend }}><CodeFields json={j} files={["a.dll"]} folder="C:/mods/t" repo={null} place={() => []} err={() => undefined} onChange={onChange} /></StoreContext.Provider>
    );
    const { rerender } = render(show(json));
    const user = userEvent.setup();
    await user.click(screen.getByRole("checkbox", { name: "Publish the source code" }));
    const closed = onChange.mock.calls[0]![0] as Record<string, unknown>;
    expect(closed).not.toHaveProperty("source");
    expect(closed.schema).toBe(2);
    rerender(show(closed));
    expect(screen.getByText(/Players are told that the source/)).toBeInTheDocument();
    expect(screen.queryByLabelText("Source repository")).toBeNull();
  });
});
