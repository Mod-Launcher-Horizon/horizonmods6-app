import { act, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

const KEYS = [{ key: "F5" }, { key: "F5", ctrlKey: true }, { key: "r", ctrlKey: true }, { key: "R", ctrlKey: true, shiftKey: true }];
/** True when the page took the key, so the web view does not load the window anew. */
const taken = async (init: KeyboardEventInit) => {
  const e = new KeyboardEvent("keydown", { ...init, bubbles: true, cancelable: true });
  await act(async () => { (document.activeElement ?? document.body).dispatchEvent(e); });
  return e.defaultPrevented;
};

it.each([["the launcher", "/", true], ["the first steps", "/onboarding", false]])("F5 and Ctrl+R never load the window anew in %s", async (_, path, onboarded) => {
  const backend = new MockBackend({ simulate: false, onboarded });
  render(<MemoryRouter initialEntries={[path]}><App backend={backend} /></MemoryRouter>);
  await screen.findByRole("heading", { level: 1 });
  const asked = vi.spyOn(backend.settings, "get");
  for (const k of KEYS) expect(await taken(k), JSON.stringify(k)).toBe(true);
  expect(asked).toHaveBeenCalledTimes(KEYS.length);
  for (const k of [{ key: "r" }, { key: "r", ctrlKey: true, altKey: true }]) expect(await taken(k), JSON.stringify(k)).toBe(false);
});
