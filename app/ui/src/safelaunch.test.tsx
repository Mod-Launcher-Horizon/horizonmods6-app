import { act, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { expect, it } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

it("shows what a Safe launch round found, and the next round can be started", async () => {
  const backend = new MockBackend({ simulate: false });
  render(<MemoryRouter><App backend={backend} /></MemoryRouter>);
  await screen.findAllByRole("button", { name: "Launch with mods" });
  const message = "The game crashed with 2 mod(s) in the test group. 2 suspect(s) left: launch Safe again to test the next group.";
  act(() => (backend as unknown as { emit(e: string, p: unknown): void }).emit("launch", { phase: "bisecting", mode: "safe", message, suspect: null }));
  expect(await screen.findByText(message, { selector: ".note" })).toBeInTheDocument();
  expect(screen.getAllByRole("button", { name: "Launch with mods" }).some((b) => !(b as HTMLButtonElement).disabled)).toBe(true);
});

it("shows how the mods loaded while the game runs, and says that Safe starts without mods", async () => {
  const backend = new MockBackend({ simulate: false });
  render(<MemoryRouter><App backend={backend} /></MemoryRouter>);
  await screen.findAllByRole("button", { name: "Launch with mods" });
  const message = "Game is running. PengVIn loaded 1 of 1 mod.";
  act(() => (backend as unknown as { emit(e: string, p: unknown): void }).emit("launch", { phase: "running", mode: "modded", message, suspect: null }));
  expect(await screen.findByText(message, { selector: ".note" })).toBeInTheDocument();
  act(() => (backend as unknown as { emit(e: string, p: unknown): void }).emit("launch", { phase: "idle", mode: null, message: "", suspect: null }));
  expect(screen.queryByText(/first launch runs without any mods/)).toBeNull();
  act(() => screen.getByRole("radio", { name: "Safe" }).click());
  expect(await screen.findByText(/first launch runs without any mods/)).toBeInTheDocument();
});

it("offers to turn off the mod that Safe launch found", async () => {
  const backend = new MockBackend({ simulate: false });
  render(<MemoryRouter><App backend={backend} /></MemoryRouter>);
  await screen.findAllByRole("button", { name: "Launch with mods" });
  const mod = (await backend.library.list()).find((m) => m.enabled)!;
  act(() => (backend as unknown as { emit(e: string, p: unknown): void }).emit("launch", { phase: "bisecting", mode: "safe", message: "Found it.", suspect: mod.ident }));
  act(() => screen.getAllByRole("button", { name: `Turn ${mod.title} off` })[0]!.click());
  expect(await screen.findByText(`${mod.title} is off now.`)).toBeInTheDocument();
});
