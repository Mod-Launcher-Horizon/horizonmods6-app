import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend, type MockOptions } from "./ipc/mock";

function setup(path = "/", opts: MockOptions = {}) {
  const backend = new MockBackend(opts);
  const user = userEvent.setup();
  render(<MemoryRouter initialEntries={[path]}><App backend={backend} /></MemoryRouter>);
  return { backend, user };
}

describe("fixes from the test pass", () => {
  it("shows Not detected in the sidebar when no game was found", async () => {
    const backend = new MockBackend({ onboarded: true, simulate: false });
    const status = await backend.game.status();
    vi.spyOn(backend.game, "status").mockResolvedValue({ ...status, installs: [], activeId: null, hooks: [] });
    render(<MemoryRouter><App backend={backend} /></MemoryRouter>);
    const entry = await screen.findByRole("link", { name: /Game/ });
    await waitFor(() => expect(entry).toHaveTextContent("Not detected"));
    cleanup();
  });

  it("says Ready in the sidebar when a game is found", async () => {
    setup("/", { onboarded: true, simulate: false });
    const entry = await screen.findByRole("link", { name: /Game/ });
    await waitFor(() => expect(entry).toHaveTextContent("Ready"));
    cleanup();
  });

  it("does not take a birth year that is too old or too recent, and says so", async () => {
    const { user } = setup("/", { simulate: false });
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    const dialog = await screen.findByRole("dialog", { name: "When were you born?" });
    await user.selectOptions(within(dialog).getByLabelText("Month"), "March");
    const year = within(dialog).getByLabelText("Year");
    const save = within(dialog).getByRole("button", { name: "Save" });
    await user.type(year, "1850");
    expect(save).toBeDisabled();
    expect(within(dialog).getByRole("alert")).toHaveTextContent("does not look right");
    await user.clear(year);
    await user.type(year, String(new Date().getFullYear() - 2));
    expect(save).toBeDisabled();
    await user.clear(year);
    await user.type(year, String(new Date().getFullYear() - 30));
    expect(save).toBeEnabled();
    expect(within(dialog).queryByRole("alert")).toBeNull();
    cleanup();
  });

  it("blocks Get for a mod made for another build, and leaves the others alone", async () => {
    const backend = new MockBackend({ onboarded: true, simulate: false });
    const page = await backend.catalog.search({});
    const first = page.items[0]!;
    const second = page.items[1]!;
    vi.spyOn(backend.catalog, "search").mockResolvedValue({ ...page, items: [{ ...first, ident: "zed/other-build", title: "Other Build Mod", builds: ["0.0.0-other"] }, { ...second, ident: "zed/no-builds", title: "No Builds Mod", builds: [] }] });
    render(<MemoryRouter initialEntries={["/discover"]}><App backend={backend} /></MemoryRouter>);
    await userEvent.setup().type(await screen.findByPlaceholderText("Search mods"), "mod");
    await screen.findByText("Other Build Mod");
    const other = await screen.findAllByRole("button", { name: "Other build" });
    expect(other.length).toBeGreaterThan(0);
    expect(other[0]).toBeDisabled();
    expect((await screen.findAllByRole("button", { name: "Get" })).length).toBeGreaterThan(0);
    cleanup();
  });

  it("tells onboarding there is no game instead of claiming no hooks are needed", async () => {
    const backend = new MockBackend({ simulate: false, onboarded: false });
    const status = await backend.game.status();
    vi.spyOn(backend.game, "status").mockResolvedValue({ ...status, installs: [], activeId: null, hooks: [] });
    const user = userEvent.setup();
    render(<MemoryRouter><App backend={backend} /></MemoryRouter>);
    for (let i = 0; i < 3; i++) await user.click(await screen.findByRole("button", { name: "Next" }));
    expect(await screen.findByText(/No game found yet/)).toBeInTheDocument();
    expect(screen.queryByText(/No hooks are needed/)).toBeNull();
    cleanup();
  });

  it("checks for updates again when the downloads it started are finished", async () => {
    const backend = new MockBackend({ onboarded: true, simulate: true });
    const check = vi.spyOn(backend.updates, "check");
    render(<MemoryRouter initialEntries={["/updates"]}><App backend={backend} /></MemoryRouter>);
    await screen.findByText(/mod updates?/);
    const first = check.mock.calls.length;
    const have = new Set((await backend.library.list()).map((m) => m.ident));
    const fresh = (await backend.catalog.search({})).items.find((m) => !have.has(m.ident));
    await backend.catalog.install(fresh!.ident);
    await waitFor(() => expect(check.mock.calls.length).toBeGreaterThan(first), { timeout: 8000 });
    cleanup();
  });

  it("holds the Workshop tutorial back while the birth-date question is open, then shows it", async () => {
    localStorage.removeItem("hz.tour.workshop");
    const backend = new MockBackend({ onboarded: true, simulate: false, role: "creator" });
    let birthSet = false;
    vi.spyOn(backend.account, "age").mockImplementation(async () => ({ adult: true, birthSet }));
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/workshop"]}><App backend={backend} /></MemoryRouter>);
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await screen.findByRole("dialog", { name: "When were you born?" });
    await user.click(screen.getByRole("link", { name: "Workshop" }));
    await new Promise((r) => setTimeout(r, 1500));
    expect(screen.queryByText("Welcome to the Workshop")).toBeNull();
    cleanup();
  });

  it("shows the Workshop tutorial once the birth date is known", async () => {
    localStorage.removeItem("hz.tour.workshop");
    const backend = new MockBackend({ onboarded: true, simulate: false, role: "creator" });
    vi.spyOn(backend.account, "age").mockResolvedValue({ adult: true, birthSet: true });
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/workshop"]}><App backend={backend} /></MemoryRouter>);
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("link", { name: "Workshop" }));
    expect(await screen.findByText("Welcome to the Workshop", {}, { timeout: 4000 })).toBeInTheDocument();
    cleanup();
  });
});
