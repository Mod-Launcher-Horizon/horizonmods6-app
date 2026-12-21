import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { readFileSync } from "node:fs";
import { MemoryRouter } from "react-router";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

function setup(path: string) {
  const backend = new MockBackend();
  const user = userEvent.setup();
  render(<MemoryRouter initialEntries={[path]}><App backend={backend} /></MemoryRouter>);
  return { backend, user };
}

describe("Loadouts", () => {
  it("creates, duplicates and activates", async () => {
    const { user, backend } = setup("/loadouts");
    await user.type(await screen.findByLabelText("New loadout name"), "Night Run");
    await user.click(screen.getByRole("button", { name: "Create" }));
    expect(await screen.findByText("Night Run")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Duplicate Night Run" }));
    expect(await screen.findByText("Night Run copy")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Activate Audio Only" }));
    await waitFor(async () => expect((await backend.loadouts.list()).find((l) => l.name === "Audio Only")?.active).toBe(true));
  });

  it("cannot delete the active loadout", async () => {
    const { user } = setup("/loadouts");
    await user.click(await screen.findByRole("button", { name: "Delete Daily Drive" }));
    await user.click(screen.getByRole("button", { name: "Delete" }));
    expect(await screen.findByText(/Switch to another loadout/)).toBeInTheDocument();
  });
});

describe("Transfers", () => {
  it("pauses and resumes a queued download", async () => {
    const { user, backend } = setup("/transfers");
    await screen.findByRole("heading", { name: "Transfers" });
    await backend.catalog.install("delta/wave-riders");
    await user.click(await screen.findByRole("button", { name: "Pause" }));
    await user.click(await screen.findByRole("button", { name: "Resume" }));
    expect(await screen.findByRole("button", { name: "Pause" })).toBeInTheDocument();
  });
});

describe("Garage", () => {
  it("filters by search and uninstalls after confirmation", async () => {
    const { user } = setup("/garage");
    await user.type(await screen.findByRole("searchbox", { name: "Search the Garage" }), "dockside");
    const table = screen.getByRole("table");
    expect(within(table).getAllByRole("row")).toHaveLength(2);
    await user.click(within(table).getByRole("button", { name: /Dockside Radio/ }));
    await user.click(screen.getByRole("button", { name: "Uninstall" }));
    await user.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Uninstall" }));
    await waitFor(() => expect(screen.queryByText("Dockside Radio")).not.toBeInTheDocument());
  });
});

describe("Tauri command map", () => {
  it("only uses hz_<area>_<verb> names and every one is documented", async () => {
    const src = readFileSync("src/ipc/tauri.ts", "utf8");
    const docs = readFileSync("docs.md", "utf8");
    const cmds = [...src.matchAll(/call(?:<[^>]*>)?\("(hz_[a-z_]+)"/g)].map((m) => m[1] as string);
    expect(cmds.length).toBeGreaterThan(40);
    for (const c of cmds) { expect(c).toMatch(/^hz_[a-z]+_[a-z_]+$/); expect(docs).toContain(`\`${c}\``); }
  });

  it("forwards the call to invoke", async () => {
    vi.resetModules();
    const invoke = vi.fn().mockResolvedValue({ ok: true });
    vi.doMock("@tauri-apps/api/core", () => ({ invoke }));
    vi.doMock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
    const { tauriBackend } = await import("./ipc/tauri");
    await tauriBackend.library.setEnabled("a/b", true);
    expect(invoke).toHaveBeenCalledWith("hz_library_set_enabled", { ident: "a/b", enabled: true });
    invoke.mockRejectedValueOnce("No such mod."); // how Tauri hands over an error
    await expect(tauriBackend.catalog.detail("a/b")).rejects.toEqual(new Error("No such mod."));
  });
});
