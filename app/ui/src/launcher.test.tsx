import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { LauncherSetting } from "./components/LauncherSetting";
import { MockBackend } from "./ipc/mock";
import { StoreContext, createAppStore } from "./state/store";

function shown() {
  const backend = new MockBackend({ simulate: false });
  const store = createAppStore(backend);
  render(<StoreContext.Provider value={{ store, backend }}><LauncherSetting /></StoreContext.Provider>);
  return { backend, user: userEvent.setup() };
}

describe("launcher setting", () => {
  it("saves a launcher with its arguments, and removes it again", async () => {
    const { backend, user } = shown();
    const save = screen.getByRole("button", { name: "Save" });
    expect(save).toBeDisabled();
    await user.type(screen.getByLabelText("Launcher program"), "C:\\Tools\\runtime\\cli.exe");
    await user.type(screen.getByLabelText("Launcher arguments"), "launch");
    await user.click(save);
    await waitFor(async () => expect(await backend.launcher.get()).toEqual({ exe: "C:\\Tools\\runtime\\cli.exe", args: "launch", standalone: false }));
    await user.click(await screen.findByRole("button", { name: "Remove" }));
    await waitFor(async () => expect((await backend.launcher.get()).exe).toBe(""));
    expect(screen.getByLabelText("Launcher program")).toHaveValue("");
  });

  it("saves a program that starts the game by itself, so the game file is not added", async () => {
    const { backend, user } = shown();
    await user.type(screen.getByLabelText("Launcher program"), "C:\\Ports\\p\\launcher.exe");
    await user.click(screen.getByRole("checkbox", { name: /starts the game by itself/ }));
    await user.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(async () => expect((await backend.launcher.get()).standalone).toBe(true));
  });

  it("fills the path from the file picker", async () => {
    const { backend, user } = shown();
    vi.spyOn(backend.system, "pickFile").mockResolvedValue("D:\\tools\\runtime-cli.exe");
    await user.click(screen.getByRole("button", { name: "Browse" }));
    expect(screen.getByLabelText("Launcher program")).toHaveValue("D:\\tools\\runtime-cli.exe");
  });

  it("does not keep something that is not an .exe", async () => {
    const { backend, user } = shown();
    await user.type(screen.getByLabelText("Launcher program"), "notes.txt");
    await user.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Save" })).toBeEnabled());
    expect((await backend.launcher.get()).exe).toBe("");
  });
});
