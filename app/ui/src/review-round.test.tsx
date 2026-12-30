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
