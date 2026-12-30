import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";
import { typedBundleCode } from "./lib/share";

const open = (path: string, backend = new MockBackend({ simulate: false })) => {
  render(<MemoryRouter initialEntries={[path]}><App backend={backend} /></MemoryRouter>);
  return { backend, user: userEvent.setup() };
};
const titles = () => [...document.querySelectorAll(".discover-main .card-title, .discover-main .spot-copy h2")].map((e) => e.textContent);
const catalogOf = async (backend: MockBackend, n: number) => {
  const one = (await backend.catalog.search({})).items[0]!;
  return Array.from({ length: n }, (_, i) => ({ ...one, ident: `ann/m${i}`, title: `Mod ${i}` }));
};
const serve = (backend: MockBackend, items: Awaited<ReturnType<typeof catalogOf>>, sections: [string, number[]][]) => {
  vi.spyOn(backend.catalog, "search").mockResolvedValue({ items, total: items.length, facets: { class: [], topic: [] } });
  vi.spyOn(backend.catalog, "discover").mockResolvedValue({ sections: sections.map(([title, at]) => ({ id: title.toLowerCase() as "featured", title, items: at.map((i) => items[i]!) })) });
};

describe("Discover shows each mod once", () => {
  it("with a small catalogue: a featured mod and one list, no shelves", async () => {
    open("/discover");
    await screen.findByRole("region", { name: "Featured mod" });
    await screen.findByRole("region", { name: "More mods" });
    expect(new Set(titles()).size).toBe(titles().length);
    expect(screen.queryByRole("heading", { name: "Trending" })).toBeNull();
    expect(screen.queryByRole("heading", { name: "New this week" })).toBeNull();
  });

  it("with enough mods: shelves without repeats, and none for fewer than three", async () => {
    const backend = new MockBackend({ simulate: false });
    serve(backend, await catalogOf(backend, 14), [["Featured", [0, 1, 2, 3]], ["Trending", [0, 1, 4, 5, 6]], ["New this week", [4, 5, 7]]]);
    open("/discover", backend);
    await screen.findByRole("heading", { name: "Trending" });
    expect(screen.getByRole("heading", { name: "Featured" })).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "New this week" })).toBeNull();
    expect(titles()).toHaveLength(14);
    expect(new Set(titles()).size).toBe(14);
  });

  it("asks about a bundle only for text that looks like one", async () => {
    expect(["dusk23", "DUSKSK", "horizon://bundle/dusksk"].map(typedBundleCode)).toEqual(["DUSK23", "DUSKSK", "DUSKSK"]);
    expect(["trafic", "Harbor", "dusk2", "TRAFIC CAR"].map(typedBundleCode)).toEqual([undefined, undefined, undefined, undefined]);
    const { user } = open("/discover");
    await user.type(await screen.findByRole("searchbox", { name: "Search mods" }), "trafic");
    await screen.findByText("Nothing matches");
    expect(screen.queryByText(/bundle code/)).toBeNull();
  });
});

describe("mod window badges", () => {
  it("says checked, program, fit and size, and nothing about fit for a mod that lists no build", async () => {
    open("/discover?mod=marlow/low-tide-traffic");
    const list = await screen.findByRole("list", { name: "At a glance" });
    expect(list).toHaveTextContent("Checked");
    expect(list).toHaveTextContent("Contains a program");
    await waitFor(() => expect(list).toHaveTextContent("Fits your game"));
    expect(list).toHaveTextContent("MB");
  });

  it("leaves out what is not true", async () => {
    const backend = new MockBackend({ simulate: false });
    const real = backend.catalog.detail.bind(backend.catalog);
    vi.spyOn(backend.catalog, "detail").mockImplementation(async (i) => ({ ...(await real(i)), builds: [] }));
    open("/discover?mod=nova-ridge/gulf-coast-dusk", backend);
    const list = await screen.findByRole("list", { name: "At a glance" });
    expect(list).not.toHaveTextContent("Contains a program");
    expect(list).not.toHaveTextContent(/your game/);
  });
});

describe("Home: since your last visit", () => {
  const note = (id: string, read: boolean, createdAt: string) => ({ id, kind: "reply", title: `Reply ${id}`, body: "", ident: "ann/one", createdAt, read });

  it("lists replies and releases that are unread or newer than the last visit", async () => {
    const backend = new MockBackend({ simulate: false });
    await backend.account.signIn();
    localStorage.setItem("hz.visit", "2026-06-01T00:00:00Z");
    backend.teamNotices = [note("old-read", true, "2026-05-01T00:00:00Z"), note("new-read", true, "2026-07-01T00:00:00Z"), note("old-unread", false, "2026-05-01T00:00:00Z")];
    const { user } = open("/", backend);
    const replies = await screen.findByRole("region", { name: "Replies to you" });
    expect(replies).toHaveTextContent("Reply new-read");
    expect(replies).toHaveTextContent("Reply old-unread");
    expect(replies).not.toHaveTextContent("Reply old-read");
    const read = vi.spyOn(backend.catalog, "notesRead");
    await user.click(within(replies).getAllByRole("button", { name: "Open" })[0]!);
    expect(read).toHaveBeenCalledWith(["new-read"]);
    expect(localStorage.getItem("hz.visit")! > "2026-06-01").toBe(true);
  });

  it("asks a guest to sign in and never asks the server for their messages", async () => {
    const backend = new MockBackend({ simulate: false });
    const notes = vi.spyOn(backend.catalog, "notes");
    open("/", backend);
    const panel = await screen.findByRole("region", { name: "Since your last visit" });
    expect(panel).toHaveTextContent("Sign in to see replies");
    expect(screen.queryByRole("region", { name: "Replies to you" })).toBeNull();
    expect(notes).not.toHaveBeenCalled();
  });
});

describe("Settings sections", () => {
  it("jumps to a section, moves focus there, and marks it", async () => {
    const { user } = open("/settings");
    const nav = await screen.findByRole("navigation", { name: "Settings sections" });
    await user.click(within(nav).getByRole("button", { name: "Saves" }));
    expect(screen.getByRole("heading", { name: "Saves" })).toHaveFocus();
    expect(within(nav).getByRole("button", { name: "Saves" })).toHaveAttribute("aria-current", "true");
  });

  it("opens the section a link names", async () => {
    open("/settings?section=appearance");
    const nav = await screen.findByRole("navigation", { name: "Settings sections" });
    await waitFor(() => expect(within(nav).getByRole("button", { name: "Appearance" })).toHaveAttribute("aria-current", "true"));
  });
});
