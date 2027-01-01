import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

type Drag = { type: "enter" | "drop"; paths: string[] } | { type: "over" | "leave" };
const listeners = vi.hoisted(() => new Set<(e: { payload: unknown }) => void>());
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: () => ({ onDragDropEvent: async (f: (e: { payload: unknown }) => void) => { listeners.add(f); return () => void listeners.delete(f); } }) }));
vi.mock("./components/WindowControls", () => ({ IS_DESKTOP: true, WindowControls: () => null }));
const drag = (payload: Drag) => act(async () => [...listeners].forEach((f) => f({ payload })));
const overlay = () => document.querySelector(".drop-overlay")?.textContent ?? null;
/** Held over the window the way the system reports it: the files are named once, then only the place moves. */
const hold = async (...paths: string[]) => { await drag({ type: "enter", paths }); await drag({ type: "over" }); return overlay(); };

const PACK = "C:/Downloads/odd.hzpack", LOADOUT = "C:/Downloads/friends.hzloadout", PICTURE = "C:/Downloads/shot.png";
beforeEach(() => { listeners.clear(); localStorage.setItem("hz.tour", "1"); });
const open = async (page: string, heading: string) => {
  const backend = new MockBackend({ simulate: false });
  const install = vi.spyOn(backend.library, "installFromFile"), importFrom = vi.spyOn(backend.loadouts, "importFrom"), saves = vi.spyOn(backend.saves, "import");
  render(<MemoryRouter initialEntries={[page]}><App backend={backend} /></MemoryRouter>);
  await screen.findByRole("heading", { level: 1, name: heading });
  return { install, importFrom, saves };
};

it("files held over the window say what dropping them does", async () => {
  await open("/garage", "Garage");
  expect(await hold(PACK)).toBe("Drop to install this mod");
  await drag({ type: "leave" });
  expect(overlay()).toBeNull();
  expect(await hold(PACK, "C:/b.hzpack")).toBe("Drop to install 2 mods");
  expect(await hold(LOADOUT)).toBe("Drop to import this loadout");
  expect(await hold(PACK, LOADOUT, PICTURE)).toBe("Drop to install this mod and import this loadout. The other file is left out");
  expect(await hold(PICTURE)).toBe("Only mods (.hzpack) and loadouts (.hzloadout) can be dropped here");
});

it("a dropped loadout is imported, and one click away", async () => {
  const { install, importFrom } = await open("/garage", "Garage");
  await hold(LOADOUT);
  await drag({ type: "drop", paths: [LOADOUT] });
  await waitFor(() => expect(importFrom).toHaveBeenCalledWith(LOADOUT));
  expect(install).not.toHaveBeenCalled();
  expect(overlay()).toBeNull();
  await screen.findByText("Loadout imported");
  expect(screen.queryByText(/Only .hzpack files/)).toBeNull();
  await userEvent.click(screen.getByRole("button", { name: "Show" }));
  expect(await screen.findByText("Imported loadout")).toBeInTheDocument();
});

it("the saves box takes saves, not mods or loadouts", async () => {
  const { install, importFrom, saves } = await open("/settings", "Settings");
  await screen.findByText(/^Drop a saves folder or .zip here/);
  const lit = () => document.querySelector(".sv-drop")!.classList.contains("over");
  expect(await hold("D:/old pc/Saves")).toBeNull();
  expect(lit()).toBe(true);
  expect(await hold(PACK)).toBe("Drop to install this mod");
  expect(lit()).toBe(false);
  await drag({ type: "drop", paths: [PACK] });
  await waitFor(() => expect(install).toHaveBeenCalledWith(PACK));
  await hold(LOADOUT);
  expect(lit()).toBe(false);
  await drag({ type: "drop", paths: [LOADOUT] });
  await waitFor(() => expect(importFrom).toHaveBeenCalledWith(LOADOUT));
  expect(saves).not.toHaveBeenCalled();
  await drag({ type: "drop", paths: ["D:/old pc/Saves"] });
  await waitFor(() => expect(saves).toHaveBeenCalledWith("D:/old pc/Saves"));
});
