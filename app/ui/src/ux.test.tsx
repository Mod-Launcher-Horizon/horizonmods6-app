import { WORKSHOP_TOUR_KEY } from "./components/Tour";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { PageEditor } from "./components/PageEditor";
import { Feedback } from "./components/Feedback";
import { MockBackend } from "./ipc/mock";
import { WORKSHOP_TOUR_EVENT } from "./components/Tour";
import { StoreContext, createAppStore } from "./state/store";

describe("mod page tabs", () => {
  it("splits the page and counts the comments on their tab", async () => {
    const backend = new MockBackend({ simulate: false });
    const user = userEvent.setup();
    const ident = (await backend.catalog.search({})).items[0]!.ident;
    render(<MemoryRouter initialEntries={[`/discover?mod=${ident}`]}><App backend={backend} /></MemoryRouter>);
    const tabs = within(await screen.findByRole("tablist", { name: "Parts of the mod page" }));
    expect(tabs.getByRole("tab", { name: "About" })).toHaveAttribute("aria-selected", "true");
    await user.click(tabs.getByRole("tab", { name: /^Comments/ }));
    expect(await tabs.findByRole("tab", { name: /^Comments \(\d+\)$/ })).toHaveAttribute("aria-selected", "true");
    expect(screen.queryByRole("heading", { name: "Rating" })).toBeNull();
  });
});

describe("page editor", () => {
  it("shows what players will see", async () => {
    const user = userEvent.setup();
    const backend = new MockBackend({ simulate: false });
    render(<MemoryRouter><StoreContext.Provider value={{ store: createAppStore(backend), backend }}><PageEditor label="About" value="**big**" onChange={() => undefined} /></StoreContext.Provider></MemoryRouter>);
    await user.click(screen.getByRole("button", { name: "Preview" }));
    expect(screen.getByText("big").tagName).toBe("STRONG");
  });
});

describe("bug reports", () => {
  it("adds the versions to a new report", async () => {
    const backend = new MockBackend({ simulate: false });
    const store = createAppStore(backend);
    await backend.account.signIn();
    store.setState({ account: await backend.account.get() });
    const add = vi.spyOn(backend.catalog, "addComment");
    const user = userEvent.setup();
    render(<MemoryRouter><StoreContext.Provider value={{ store, backend }}><Feedback ident="sable/x" part="bugs" rev="1.2.0" /></StoreContext.Provider></MemoryRouter>);
    await user.type(await screen.findByRole("textbox", { name: "Report a bug" }), "It crashes");
    await user.click(screen.getByRole("button", { name: "Send report" }));
    await waitFor(() => expect(add).toHaveBeenCalledWith("sable/x", expect.stringMatching(/^It crashes\n\n\[.*mod 1\.2\.0\]$/), undefined, true));
  });
});

describe("Workshop", () => {
  it("sends the before and after pair the creator made", async () => {
    localStorage.clear();
    localStorage.setItem(WORKSHOP_TOUR_KEY, "1"); // the tour opens on a first visit and would cover the page half way through
    const backend = new MockBackend({ simulate: false });
    const send = vi.spyOn(backend.workshop, "setGallery");
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/workshop"]}><App backend={backend} /></MemoryRouter>);
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("button", { name: "Choose folder" }));
    await user.click(await screen.findByRole("button", { name: /screenshots\/coast\.png/ }));
    await user.click(screen.getByRole("button", { name: /screenshots\/pier\.jpg/ }));
    await user.selectOptions(screen.getByLabelText("Before"), "screenshots/pier.jpg");
    await user.selectOptions(screen.getByLabelText("After"), "screenshots/coast.png");
    await user.click(screen.getByRole("button", { name: "Make pair" }));
    await user.click(await screen.findByRole("button", { name: "Send screenshots now" }, { timeout: 5000 }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(expect.any(String), expect.any(Array), undefined, [[1, 0]]));
  }, 20_000); // a long walk through the Workshop: more than the default 5 s on a busy machine
});

describe("what the reviews found", () => {
  const alone = async (props: Partial<Parameters<typeof Feedback>[0]>, signedIn: boolean) => {
    const backend = new MockBackend({ simulate: false });
    const store = createAppStore(backend);
    if (signedIn) await backend.account.signIn();
    store.setState({ account: await backend.account.get() });
    const user = userEvent.setup();
    const onInfo = vi.fn();
    const draw = () => render(<MemoryRouter><StoreContext.Provider value={{ store, backend }}><Feedback ident="sable/x" onInfo={onInfo} {...props} /></StoreContext.Provider></MemoryRouter>);
    return { backend, user, onInfo, draw };
  };

  it("tells a guest how to write on the comments tab", async () => {
    (await alone({ part: "comments" }, false)).draw();
    expect(await screen.findByRole("link", { name: "Sign in to comment" })).toBeInTheDocument();
  });

  it("counts one less after a comment is deleted", async () => {
    const { backend, user, onInfo, draw } = await alone({ part: "comments" }, true);
    await backend.catalog.addComment("sable/x", "to be removed");
    draw();
    await user.click(await screen.findByRole("button", { name: "Delete" }));
    await waitFor(() => expect(onInfo).toHaveBeenLastCalledWith(expect.objectContaining({ comments: 0 })));
  });

  it("opens straight on the bug list, asking for it once", async () => {
    const backend = new MockBackend({ simulate: false });
    const asked = vi.spyOn(backend.catalog, "comments");
    const ident = (await backend.catalog.search({})).items[0]!.ident;
    render(<MemoryRouter initialEntries={[`/discover?mod=${ident}&tab=bugs`]}><App backend={backend} /></MemoryRouter>);
    expect(await screen.findByRole("tab", { name: /^Bug reports/ })).toHaveAttribute("aria-selected", "true");
    await new Promise((ok) => setTimeout(ok, 50));
    expect(asked.mock.calls.map((c) => c[2])).toEqual([true]);
  });

  it("switches the Workshop to the tab the tutorial is talking about", async () => {
    localStorage.clear();
    const backend = new MockBackend({ simulate: false });
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/workshop"]}><App backend={backend} /></MemoryRouter>);
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("tab", { name: "Page text" }));
    window.dispatchEvent(new Event(WORKSHOP_TOUR_EVENT));
    const tour = within(await screen.findByRole("dialog", { name: "Tutorial" }));
    await user.click(tour.getByRole("button", { name: "Next" }));
    await user.click(tour.getByRole("button", { name: "Next" }));
    expect(screen.getByRole("tab", { name: "New version" })).toHaveAttribute("aria-selected", "true");
  });

  it("marks every chosen line, once", async () => {
    const backend = new MockBackend({ simulate: false });
    const change = vi.fn();
    const user = userEvent.setup();
    render(<MemoryRouter><StoreContext.Provider value={{ store: createAppStore(backend), backend }}><PageEditor label="About" value={"one\n- two"} onChange={change} /></StoreContext.Provider></MemoryRouter>);
    const box = screen.getByRole("textbox", { name: "About" }) as HTMLTextAreaElement;
    box.setSelectionRange(0, box.value.length);
    await user.click(screen.getByRole("button", { name: "List" }));
    expect(change).toHaveBeenCalledWith("- one\n- two");
  });
});

describe("what the second review found", () => {
  it("does not put a mod version into the report of someone who has not installed it", async () => {
    const backend = new MockBackend({ simulate: false });
    await backend.account.signIn();
    const have = new Set((await backend.library.list()).map((m) => m.ident));
    const ident = (await backend.catalog.search({})).items.find((m) => !have.has(m.ident))!.ident;
    render(<MemoryRouter initialEntries={[`/discover?mod=${ident}&tab=bugs`]}><App backend={backend} /></MemoryRouter>);
    await screen.findByRole("textbox", { name: "Report a bug" });
    expect(screen.queryByText(/Added to your report:.*mod /)).toBeNull();
  });

  it("leaves the line after the selection alone", async () => {
    const backend = new MockBackend({ simulate: false });
    const change = vi.fn();
    const user = userEvent.setup();
    render(<MemoryRouter><StoreContext.Provider value={{ store: createAppStore(backend), backend }}><PageEditor label="About" value={"one\ntwo"} onChange={change} /></StoreContext.Provider></MemoryRouter>);
    (screen.getByRole("textbox", { name: "About" }) as HTMLTextAreaElement).setSelectionRange(0, 4);
    await user.click(screen.getByRole("button", { name: "List" }));
    expect(change).toHaveBeenCalledWith("- one\ntwo");
  });
});
