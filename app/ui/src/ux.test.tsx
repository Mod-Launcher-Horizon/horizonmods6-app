import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { PageEditor } from "./components/PageEditor";
import { Feedback } from "./components/Feedback";
import { MockBackend } from "./ipc/mock";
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
    await user.click(screen.getByRole("button", { name: "Send screenshots now" }));
    await waitFor(() => expect(send).toHaveBeenCalledWith(expect.any(String), expect.any(Array), undefined, [[1, 0]]));
  });
});
