import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { expect, it, vi } from "vitest";
import { App } from "./App";
import type { ModUpdate, Transfer } from "./ipc/contract";
import { MockBackend } from "./ipc/mock";

/** Answers as the launcher does: a download that is open is given back, and a mod that is current refuses. */
function launcher() {
  const backend = new MockBackend({ simulate: false });
  const b = backend as unknown as { mods: { ident: string; rev: string }[]; tr: Transfer[]; emit(e: string, p?: unknown): void };
  const to: Record<string, string> = { "kestrel/neon-pavement": "1.3.0", "lumen/harbor-lights": "9.0.0" };
  const due = (): ModUpdate[] => b.mods.filter((m) => to[m.ident] && m.rev !== to[m.ident]).map((m) => ({ ident: m.ident, from: m.rev, to: to[m.ident]!, policy: "notify", compat: "compatible" }));
  const tell = () => b.emit("transfers", b.tr.map((t) => ({ ...t })));
  vi.spyOn(backend.updates, "check").mockImplementation(async () => ({ checkedAt: "", mods: due(), app: { current: "0.1.0", available: null, forced: false } }));
  const apply = vi.spyOn(backend.updates, "applyMod").mockImplementation(async (ident) => {
    const u = due().find((x) => x.ident === ident);
    if (!u) throw new Error("This mod is already up to date.");
    const open = b.tr.find((t) => t.ident === ident && t.state !== "done");
    if (open) return { ...open };
    const t: Transfer = { id: ident, ident, rev: u.to, state: "queued", bytesDone: 0, bytesTotal: 10, bytesPerSec: 0, error: null };
    b.tr.push(t);
    tell();
    return { ...t };
  });
  const finish = (ident: string) => { b.tr.find((t) => t.id === ident)!.state = "done"; b.mods.find((m) => m.ident === ident)!.rev = to[ident]!; tell(); b.emit("library"); };
  return { backend, apply, finish };
}

it("says which updates are in Transfers, and drops one that is in while another one is paused", async () => {
  const { backend, apply, finish } = launcher();
  const user = userEvent.setup();
  render(<MemoryRouter initialEntries={["/updates"]}><App backend={backend} /></MemoryRouter>);
  expect(await screen.findByText("2 mod updates · 2 ready to install")).toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Update all compatible" }));
  expect(await screen.findByText("2 mod updates · 2 in Transfers · 0 ready to install")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Update neon-pavement" })).toBeNull();

  await act(async () => { await backend.transfers.pause("kestrel/neon-pavement"); finish("lumen/harbor-lights"); });
  expect(await screen.findByText("1 mod update · 1 in Transfers · 0 ready to install")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Update harbor-lights" })).toBeNull();
  expect(screen.getByRole("button", { name: "Update all compatible" })).toBeDisabled();
  expect(apply).toHaveBeenCalledTimes(2);
  await user.click(screen.getByRole("link", { name: /: paused, open Transfers$/ }));
  expect(await screen.findByRole("heading", { name: "Transfers" })).toBeInTheDocument();
});

it("offers Update again after the download was cancelled", async () => {
  const { backend } = launcher();
  const user = userEvent.setup();
  render(<MemoryRouter initialEntries={["/updates"]}><App backend={backend} /></MemoryRouter>);
  await user.click(await screen.findByRole("button", { name: "Update neon-pavement" }));
  await waitFor(() => expect(screen.queryByRole("button", { name: "Update neon-pavement" })).toBeNull());
  await act(() => backend.transfers.cancel("kestrel/neon-pavement"));
  expect(await screen.findByRole("button", { name: "Update neon-pavement" })).toBeEnabled();
});
