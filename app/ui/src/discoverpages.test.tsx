import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { CommentBody } from "./components/Feedback";
import { ModView } from "./components/ModView";
import { createBackend } from "./ipc";
import { MockBackend } from "./ipc/mock";
import { tauriBackend } from "./ipc/tauri";
import { StoreContext, createAppStore } from "./state/store";

const open = (backend: MockBackend) => render(<MemoryRouter initialEntries={["/discover"]}><App backend={backend} /></MemoryRouter>);

describe("Discover", () => {
  afterEach(() => { Reflect.deleteProperty(window, "__TAURI_INTERNALS__"); });

  it("uses the made-up catalog in the browser preview only", () => {
    expect(createBackend()).toBeInstanceOf(MockBackend);
    Reflect.set(window, "__TAURI_INTERNALS__", {});
    expect(createBackend()).toBe(tauriBackend);
  });

  it("shows the server's own message when a request is refused", async () => {
    const backend = new MockBackend({ simulate: false });
    vi.spyOn(backend.catalog, "search").mockRejectedValue(new Error("This account is suspended."));
    open(backend);
    expect(await screen.findByText(/This account is suspended/)).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "All mods" })).toBeNull();
  });

  it("says how many mods there are, who made each, and loads the next page", async () => {
    const backend = new MockBackend({ simulate: false });
    const all = await backend.catalog.search({});
    const search = vi.spyOn(backend.catalog, "search").mockImplementation(async (q) => ({ ...all, total: 4, items: q.page === 2 ? all.items.slice(2, 4) : all.items.slice(0, 2) }));
    const user = userEvent.setup();
    open(backend);
    const list = await screen.findByRole("region", { name: "All mods" });
    expect(within(list).getByRole("status")).toHaveTextContent("4 mods");
    expect(within(list).getAllByRole("article")).toHaveLength(2);
    expect(within(list).getAllByText(`by ${all.items[0]!.owner}`).length).toBeGreaterThan(0);
    await user.click(within(list).getByRole("button", { name: "Show more" }));
    await waitFor(() => expect(within(list).getAllByRole("article")).toHaveLength(4));
    expect(within(list).queryByRole("button", { name: "Show more" })).toBeNull();

    // code is asked of the server, not picked out of one page
    await user.click(screen.getByLabelText("Contains code"));
    await waitFor(() => expect(search.mock.calls.map(([q]) => q.class)).toEqual(expect.arrayContaining(["plugin", "hook"])));
  });
});

describe("mod pages", () => {
  it("collapses blank lines and folds long comments", async () => {
    const user = userEvent.setup();
    const { container } = render(<CommentBody text={`R2 test${"\n".repeat(1500)}end \u202Eexe.txt`} />);
    expect(container.querySelector(".fb-body")!.textContent).toBe("R2 test\n\nend exe.txt");
    render(<CommentBody text={"line\n".repeat(20)} />);
    await user.click(screen.getByRole("button", { name: "Show more" }));
    expect(screen.getByRole("button", { name: "Show less" })).toBeInTheDocument();
  });

  it("lists the newest versions first and the rest on request", async () => {
    const user = userEvent.setup();
    const versions = Array.from({ length: 12 }, (_, i) => ({ rev: `1.${12 - i}.0`, channel: "release", size: 1000, changelog: "" }));
    const backend = new MockBackend({ simulate: false });
    render(
      <MemoryRouter><StoreContext.Provider value={{ store: createAppStore(backend), backend }}>
        <ModView mod={{ ident: "ann/one", title: "One", blurb: "", class: "asset", nsfw: false, owner: "ann", rev: "1.12.0", builds: [], topics: [], versions }} sources={[]} />
      </StoreContext.Provider></MemoryRouter>,
    );
    expect(screen.queryByText("1.7.0")).toBeNull();
    await user.click(screen.getByRole("button", { name: "Show all 12 versions" }));
    expect(screen.getByText("1.1.0")).toBeInTheDocument();
  });

  it("loads older comments", async () => {
    const backend = new MockBackend({ simulate: false });
    const c = (id: string) => ({ id, author: "ann", body: `comment ${id}`, createdAt: "2026-12-01T00:00:00Z", editedAt: null });
    vi.spyOn(backend.catalog, "comments").mockImplementation(async (_i, page) => (page === 2 ? { items: [c("2"), c("3")], next: null } : { items: [c("1"), c("2")], next: 2 }));
    const user = userEvent.setup();
    const ident = (await backend.catalog.search({})).items[0]!.ident;
    render(<MemoryRouter initialEntries={[`/discover?mod=${ident}`]}><App backend={backend} /></MemoryRouter>);
    await user.click(await screen.findByRole("tab", { name: /^Comments/ }));
    await user.click(await screen.findByRole("button", { name: "Older comments" }));
    expect(await screen.findByText("comment 3")).toBeInTheDocument();
    expect(screen.getAllByText("comment 2")).toHaveLength(1);
    expect(screen.queryByRole("button", { name: "Older comments" })).toBeNull();
  });
});
