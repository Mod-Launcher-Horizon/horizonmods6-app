import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";
import { formatBytes } from "./lib/status";
import { importNotes } from "./screens/Loadouts";

const base = { id: "1", name: "Shared", active: false, enabledCount: 1, updatedAt: "2027-01-15T00:00:00Z" };

describe("importing a loadout", () => {
  it("says nothing more when everything it turns on is installed", () => {
    expect(importNotes({ ...base, missing: [], revokedPins: [] })).toEqual([]);
  });

  it("names the mods that aren't installed (issue 61)", () => {
    const [note] = importNotes({ ...base, missing: ["ann/ghost"] });
    expect(note).toContain("1 mod isn't installed");
    expect(note).toContain("ann/ghost");
  });

  it("says when a pinned version was revoked and dropped (issue 62)", () => {
    const notes = importNotes({ ...base, missing: ["a/b", "c/d"], droppedPins: ["ann/one 1.3.0 (malware)"] });
    expect(notes).toHaveLength(2);
    expect(notes[0]).toContain("2 mods aren't installed");
    expect(notes[1]).toContain("revoked");
    expect(notes[1]).toContain("ann/one 1.3.0 (malware)");
  });
});

describe("sharing a loadout", () => {
  async function setup(path: string, signedIn = true) {
    const backend = new MockBackend({ simulate: false });
    const user = userEvent.setup();
    if (signedIn) await backend.account.signIn();
    render(<MemoryRouter initialEntries={[path]}><App backend={backend} /></MemoryRouter>);
    return { backend, user };
  }

  it("gives a code, names what is left out, and can take the code back", async () => {
    const { backend, user } = await setup("/loadouts");
    const unshare = vi.spyOn(backend.loadouts, "unshare");
    await user.click(await screen.findByRole("button", { name: "Share Daily Drive" }));
    const dialog = await screen.findByRole("dialog", { name: "Share “Daily Drive”" });
    expect(dialog).toHaveTextContent("DUSK23");
    expect(dialog).toHaveTextContent("/bundles/dusk23");
    expect(within(dialog).getByRole("list", { name: "Left out" })).toHaveTextContent("Pulse runtime: not published on HorizonMods");
    await user.click(within(dialog).getByRole("button", { name: "Stop sharing" }));
    expect(unshare).not.toHaveBeenCalled(); // asked first, as from the list
    await user.click(within(await screen.findByRole("dialog", { name: "Stop sharing DUSK23?" })).getByRole("button", { name: "Stop sharing" }));
    await waitFor(() => expect(unshare).toHaveBeenCalledWith("DUSK23"));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Share “Daily Drive”" })).toBeNull());
  });

  it("offers a guest to sign in instead", async () => {
    const { user } = await setup("/loadouts", false);
    await user.click(await screen.findByRole("button", { name: "Share Daily Drive" }));
    const ask = await screen.findByRole("dialog", { name: "Sign in to share" });
    expect(within(ask).getByRole("button", { name: "Sign in" })).toBeInTheDocument();
  });

  it("lists the codes shared before, to copy their web link or stop them", async () => {
    const { user } = await setup("/loadouts");
    await user.click(await screen.findByRole("button", { name: "Share Daily Drive" }));
    await user.click(within(await screen.findByRole("dialog", { name: "Share “Daily Drive”" })).getByRole("button", { name: "Close" }));
    const list = await screen.findByRole("region", { name: "Your shared codes" });
    await user.click(within(list).getByRole("button", { name: "Copy web link of DUSK23" }));
    expect(await navigator.clipboard.readText()).toBe("https://horizonmods.horizon-gateway.workers.dev/bundles/dusk23");
    await user.click(within(list).getByRole("button", { name: "Stop sharing DUSK23" }));
    await user.click(within(await screen.findByRole("dialog", { name: "Stop sharing DUSK23?" })).getByRole("button", { name: "Stop sharing" }));
    await waitFor(() => expect(screen.getByRole("region", { name: "Your shared codes" })).toHaveTextContent("not sharing anything now"));
  });

  it("shows each mod's size and the total in the Garage", async () => {
    const { backend } = await setup("/garage");
    const list = await backend.library.list();
    expect(await screen.findByText(`${list.length} mods installed, ${formatBytes(list.length * 48_000_000)} on disk.`)).toBeInTheDocument();
    expect(screen.getAllByRole("cell", { name: "48.0 MB" })).toHaveLength(list.length);
  });
});
