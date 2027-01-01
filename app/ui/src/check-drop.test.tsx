import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

type Drag = { payload: { type: "over" } | { type: "drop"; paths: string[] } };
const listeners = vi.hoisted(() => new Set<(e: Drag) => void>());
vi.mock("@tauri-apps/api/webview", () => ({ getCurrentWebview: () => ({ onDragDropEvent: async (f: (e: Drag) => void) => { listeners.add(f); return () => void listeners.delete(f); } }) }));
vi.mock("./components/WindowControls", () => ({ IS_DESKTOP: true, WindowControls: () => null }));
const drag = (payload: Drag["payload"]) => act(async () => [...listeners].forEach((f) => f({ payload })));

describe("a file dropped on the window", () => {
  beforeEach(() => { listeners.clear(); localStorage.setItem("hz.tour", "1"); });
  const garage = async () => {
    const backend = new MockBackend({ simulate: false });
    const install = vi.spyOn(backend.library, "installFromFile");
    const hash = vi.spyOn(backend.system, "fileHash");
    render(<MemoryRouter initialEntries={["/garage"]}><App backend={backend} /></MemoryRouter>);
    const check = await screen.findByRole("button", { name: "Check a file" });
    return { install, hash, check };
  };

  it("is checked and not installed while Check a file is open", async () => {
    const { install, hash, check } = await garage();
    await userEvent.click(check);
    await drag({ type: "drop", paths: ["C:/Downloads/odd.hzpack"] });
    expect(install).not.toHaveBeenCalled();
    expect(await screen.findByText("odd.hzpack")).toBeInTheDocument();
    expect(hash).toHaveBeenCalledWith("C:/Downloads/odd.hzpack");
    await drag({ type: "over" });
    expect(screen.queryByText("Drop a .hzpack file to install it")).toBeNull();
    await drag({ type: "drop", paths: ["C:/a.zip", "C:/b.zip"] });
    expect(screen.getByRole("alert")).toHaveTextContent("Drop one file at a time.");
    expect(hash).toHaveBeenCalledTimes(1);
  });

  it("is installed again once that window is closed", async () => {
    const { install, hash, check } = await garage();
    await userEvent.click(check);
    await userEvent.keyboard("{Escape}");
    await drag({ type: "drop", paths: ["C:/Downloads/odd.hzpack"] });
    await waitFor(() => expect(install).toHaveBeenCalledWith("C:/Downloads/odd.hzpack"));
    expect(hash).not.toHaveBeenCalled();
  });
});
