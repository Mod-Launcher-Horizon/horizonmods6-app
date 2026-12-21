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
