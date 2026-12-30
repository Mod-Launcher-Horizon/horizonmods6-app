import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { ChangelogEdit } from "./components/ChangelogEdit";
import { PublishTokens } from "./components/PublishTokens";
import type { WorkshopVersion } from "./ipc/contract";
import { MockBackend } from "./ipc/mock";
import { createAppStore, StoreContext } from "./state/store";

async function app(path: string) {
  const backend = new MockBackend({ simulate: false });
  await backend.account.signIn();
  const user = userEvent.setup();
  render(<MemoryRouter initialEntries={[path]}><App backend={backend} /></MemoryRouter>);
  return { backend, user };
}
const wrap = (backend: MockBackend, store: ReturnType<typeof createAppStore>, ui: React.ReactNode) => <StoreContext.Provider value={{ store, backend }}>{ui}</StoreContext.Provider>;

describe("publish tokens", () => {
  it("keeps a new token until it is dismissed, also when the panel was left", async () => {
    const backend = new MockBackend({ simulate: false });
    const store = createAppStore(backend);
    const first = render(wrap(backend, store, <PublishTokens ident="marlow/x" />));
    await userEvent.type(await screen.findByLabelText("Token name"), "ci");
    await userEvent.click(screen.getByRole("button", { name: "Make token" }));
    await screen.findByLabelText("New publish token");
    first.unmount();
    render(wrap(backend, store, <PublishTokens ident="marlow/x" />));
    expect(screen.getByLabelText("New publish token")).toHaveValue("hzp_example-token-shown-once");
  });

  it("is off without a verified repository, and says why", async () => {
    const backend = new MockBackend({ simulate: false });
    render(wrap(backend, createAppStore(backend), <PublishTokens ident="marlow/x" verified={false} />));
    await userEvent.type(await screen.findByLabelText("Token name"), "ci");
    expect(screen.getByRole("button", { name: "Make token" })).toBeDisabled();
    expect(screen.getByRole("status")).toHaveTextContent("verify one in the Repository card first");
  });
});

describe("the changelog editor", () => {
  it("previews the Markdown players will read", async () => {
    const backend = new MockBackend({ simulate: false });
    render(wrap(backend, createAppStore(backend), <ChangelogEdit ident="marlow/x" version={{ rev: "1.0.0", changelog: "**Bold** fix" } as WorkshopVersion} />));
    await userEvent.click(screen.getByRole("button", { name: "Edit changelog of 1.0.0" }));
    await userEvent.click(screen.getByRole("button", { name: "Preview" }));
    expect(within(screen.getByRole("region", { name: "Preview of the changelog of 1.0.0" })).getByText("Bold").tagName).toBe("STRONG");
  });
});

describe("a player's installed mods", () => {
  it("can be updated or opened where they are looked at", async () => {
    const { backend, user } = await app("/discover?mod=kestrel/neon-pavement");
    const applied = vi.spyOn(backend.updates, "applyMod");
    const dialog = await screen.findByRole("dialog", { name: "Mod details" });
    expect(await within(dialog).findByRole("button", { name: "Open in Garage" })).toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: "Installed" })).toBeNull();
    // the check the app makes by itself comes a few seconds after the start
    const update = await within(dialog).findByRole("button", { name: "Update to 1.3.0" }, { timeout: 8000 });
    await user.click(update);
    await waitFor(() => expect(applied).toHaveBeenCalledWith("kestrel/neon-pavement"));
    expect(await screen.findByText("Update added to Transfers")).toBeInTheDocument();
  }, 15_000);

  it("shows no 'nothing matches' under a code, and a friend's set can be saved as a loadout", async () => {
    const { backend, user } = await app("/discover");
    await user.type(await screen.findByRole("searchbox", { name: "Search mods" }), "DUSK23");
    expect(await screen.findByRole("button", { name: "Open the bundle" })).toBeInTheDocument();
    await new Promise((r) => setTimeout(r, 400));
    expect(screen.queryByText("Nothing matches")).toBeNull();
    const made = vi.spyOn(backend.loadouts, "from");
    vi.spyOn(backend.catalog, "bundle").mockResolvedValue({ code: "DUSK23", title: "Friend's set", blurb: "", curator: "kestrel", idents: ["kestrel/neon-pavement"] });
    await user.click(screen.getByRole("button", { name: "Open the bundle" }));
    await user.click(await screen.findByRole("button", { name: "Save as a loadout" }));
    expect(await screen.findByText(/Saved as the loadout “Friend's set”/)).toBeInTheDocument();
    expect(made).toHaveBeenCalledWith("Friend's set", ["kestrel/neon-pavement"]);
  });
});

describe("round two", () => {
  it("shows an update as queued, so it is not asked for twice", async () => {
    const { backend, user } = await app("/discover?mod=kestrel/neon-pavement");
    vi.spyOn(backend.updates, "applyMod").mockReturnValue(new Promise(() => {}));
    const dialog = await screen.findByRole("dialog", { name: "Mod details" });
    await user.click(await within(dialog).findByRole("button", { name: "Update to 1.3.0" }, { timeout: 8000 }));
    expect(within(dialog).getByRole("button", { name: "Queued" })).toBeDisabled();
  }, 15_000);

  it("can show only the mods with an update in the Garage", async () => {
    const { user } = await app("/garage");
    await user.click(await screen.findByRole("button", { name: "Update available (1)" }, { timeout: 8000 }));
    expect(within(screen.getByRole("table")).getAllByRole("row")).toHaveLength(2);
  }, 15_000);

  it("says so when the shared codes can't be loaded, and tries again", async () => {
    const backend = new MockBackend({ simulate: false });
    await backend.account.signIn();
    const shared = vi.spyOn(backend.loadouts, "shared").mockRejectedValueOnce(new Error("offline"));
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/loadouts"]}><App backend={backend} /></MemoryRouter>);
    await user.click(await screen.findByRole("button", { name: "Retry" }));
    await waitFor(() => expect(shared).toHaveBeenCalledTimes(2));
  });

  it("moves to the next code after one is stopped", async () => {
    const backend = new MockBackend({ simulate: false });
    await backend.account.signIn();
    vi.spyOn(backend.loadouts, "shared").mockResolvedValue([{ code: "AAAA23", title: "A", mods: [] }, { code: "BBBB23", title: "B", mods: [] }]);
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/loadouts"]}><App backend={backend} /></MemoryRouter>);
    await user.click(await screen.findByRole("button", { name: "Stop sharing AAAA23" }));
    await user.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Stop sharing" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Copy code BBBB23" })).toHaveFocus());
  });

  it("moves the focus once: cancel returns to the button, and a later reload leaves a dialog alone", async () => {
    const backend = new MockBackend({ simulate: false });
    await backend.account.signIn();
    vi.spyOn(backend.loadouts, "shared").mockResolvedValue([{ code: "AAAA23", title: "A", mods: [] }, { code: "BBBB23", title: "B", mods: [] }]);
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/loadouts"]}><App backend={backend} /></MemoryRouter>);
    await user.click(await screen.findByRole("button", { name: "Stop sharing AAAA23" }));
    await user.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Stop sharing" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Copy code BBBB23" })).toHaveFocus());

    const row = screen.getByRole("button", { name: "Stop sharing BBBB23" });
    await user.click(row);
    await user.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Cancel" }));
    expect(row).toHaveFocus();

    await user.click(screen.getByRole("button", { name: "Share Daily Drive" }));
    const dialog = await screen.findByRole("dialog", { name: "Share “Daily Drive”" });
    await waitFor(() => expect(screen.getByRole("button", { name: "Copy code AAAA23" })).toBeInTheDocument()); // reloaded
    expect(dialog.contains(document.activeElement)).toBe(true);
  });

  it("stops offering a token that was revoked elsewhere", async () => {
    const backend = new MockBackend({ simulate: false });
    const store = createAppStore(backend);
    store.getState().keepToken("marlow/x", { id: "gone", name: "ci", token: "hzp_old" });
    render(wrap(backend, store, <PublishTokens ident="marlow/x" />));
    await waitFor(() => expect(screen.queryByLabelText("New publish token")).toBeNull());
  });
});
