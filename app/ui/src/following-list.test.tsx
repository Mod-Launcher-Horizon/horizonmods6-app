import { MemoryRouter } from "react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

const at = async (path: string, backend: MockBackend) => { await backend.account.signIn(); render(<MemoryRouter initialEntries={[path]}><App backend={backend} /></MemoryRouter>); };
/** A launcher whose server does not say who you follow until `down.now` is false. */
function unsure() {
  const backend = new MockBackend({ simulate: false });
  const ask = backend.catalog.following;
  const down = { now: true };
  backend.catalog.following = async () => { if (down.now) throw new Error("The server did not answer"); return ask(); };
  return { backend, down };
}

describe("who you follow", () => {
  it("says when the list could not be loaded, and loads it again when asked", async () => {
    const { backend, down } = unsure();
    await backend.catalog.follow("kestrel");
    await at("/sign-in", backend);
    await userEvent.click(await screen.findByRole("tab", { name: /^Following/ }));
    expect(await screen.findByText("Could not load who you follow.")).toBeInTheDocument();
    expect(screen.queryByText(/You follow no one yet/)).toBeNull();
    down.now = false;
    await userEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("button", { name: "@kestrel" })).toBeInTheDocument();
  });

  it("moves the keyboard to the next row after Unfollow, and to the tab after the last", async () => {
    const backend = new MockBackend({ simulate: false });
    for (const f of (await backend.catalog.following()).creators) await backend.catalog.unfollow(f);
    for (const f of (await backend.catalog.following()).mods) await backend.catalog.unfollow(f);
    await backend.catalog.follow("kestrel");
    await backend.catalog.follow("tidewater");
    await at("/sign-in", backend);
    await userEvent.click(await screen.findByRole("tab", { name: /^Following/ }));
    await userEvent.click((await screen.findAllByRole("button", { name: "Unfollow" }))[0]!);
    await waitFor(() => expect(screen.getAllByRole("button", { name: "Unfollow" })).toHaveLength(1));
    await waitFor(() => expect(screen.getByRole("button", { name: "Unfollow" })).toHaveFocus());
    await userEvent.keyboard("{Enter}");
    await waitFor(() => expect(screen.getByRole("tab", { name: /^Following/ })).toHaveFocus());
  });

  it("does not offer Follow on a profile when it is not known", async () => {
    const { backend, down } = unsure();
    await backend.catalog.follow("kestrel");
    await at("/creator/kestrel", backend);
    const again = await screen.findByRole("button", { name: "Check Follow again" });
    expect(screen.queryByRole("button", { name: "Follow" })).toBeNull();
    down.now = false;
    await userEvent.click(again);
    expect(await screen.findByRole("button", { name: "Following" })).toBeInTheDocument();
  });
});

it("the keyboard stays in the Garage after a mod is uninstalled", async () => {
  const backend = new MockBackend({ simulate: false });
  const [mod] = await backend.library.list();
  await at("/garage", backend);
  const table = await screen.findByRole("region", { name: "Installed mods" });
  await userEvent.click(within(table).getByText(mod!.title));
  await userEvent.click(await screen.findByRole("button", { name: "Uninstall" }));
  await userEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Uninstall" }));
  await waitFor(() => expect(within(table).queryByText(mod!.title)).toBeNull());
  await waitFor(() => expect(screen.getByRole("heading", { name: "Garage" })).toHaveFocus());
});
