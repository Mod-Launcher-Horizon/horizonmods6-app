import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

beforeEach(() => localStorage.setItem("hz.tour", "1"));
afterEach(() => { cleanup(); localStorage.clear(); });

const toBuild = async (backend: MockBackend) => {
  const user = userEvent.setup();
  render(<MemoryRouter initialEntries={["/workshop"]}><App backend={backend} /></MemoryRouter>);
  await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
  await user.click(await screen.findByRole("button", { name: "Choose folder" }));
  await user.click(await screen.findByRole("button", { name: "Continue" }));
  await screen.findByText(/The source of the code is missing \(see/);
  await user.click(screen.getByRole("button", { name: "Continue" }));
  return user;
};
const withFiles = async (backend: MockBackend, added: string[]) => {
  const scan = await backend.workshop.scanFolder("C:/mods/t");
  vi.spyOn(backend.workshop, "scanFolder").mockResolvedValue({ ...scan, files: [...scan.files, ...added] });
};

describe("building a pack", () => {
  it("stops when a file appeared that the creator has not seen, and builds on the next press", async () => {
    const backend = new MockBackend({ simulate: false });
    const user = await toBuild(backend);
    const build = vi.spyOn(backend.workshop, "buildPack");
    await withFiles(backend, ["notes.txt", ".npmrc"]);
    await user.click(await screen.findByRole("button", { name: "Build pack" }));
    expect(await screen.findByText(/New files in the folder/)).toHaveTextContent("New files");
    expect(screen.getByRole("alert")).toHaveTextContent("notes.txt");
    expect(screen.getByRole("alert")).not.toHaveTextContent(".npmrc"); // hidden files start out left off
    expect(build).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Build pack" }));
    expect(await screen.findByText(/Built · /)).toBeInTheDocument();
    expect(build).toHaveBeenCalledOnce();
    expect(build.mock.calls[0]![2]).toContain(".npmrc");
    expect(build.mock.calls[0]![2]).not.toContain("notes.txt"); // seen now, and left ticked
    expect(screen.queryByText(/New files in the folder/)).not.toBeInTheDocument();
  });

  it("does not stop for the pack.json the build writes itself", async () => {
    const backend = new MockBackend({ simulate: false });
    const user = await toBuild(backend);
    await withFiles(backend, ["pack.json"]);
    await user.click(await screen.findByRole("button", { name: "Build pack" }));
    expect(await screen.findByText(/Built · /)).toBeInTheDocument();
  });

  it("says that a changelog is too long before anything is sent", async () => {
    const backend = new MockBackend({ simulate: false });
    const user = await toBuild(backend);
    await user.click(await screen.findByRole("button", { name: "Build pack" }));
    const box = await screen.findByLabelText("Changelog");
    await user.click(box);
    await user.paste("x".repeat(2001));
    expect(screen.getByText(/2001\/2000\. Shorten it to publish\./)).toBeInTheDocument();
    for (const b of screen.getAllByRole("button", { name: /^Publish/ })) expect(b).toBeDisabled();
  });
});

describe("a loadout", () => {
  it("can be renamed", async () => {
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/loadouts"]}><App backend={new MockBackend({ simulate: false })} /></MemoryRouter>);
    const [first] = await screen.findAllByRole("button", { name: /^Rename / });
    await user.click(first!);
    const input = screen.getByRole("textbox", { name: /^New name for / });
    await user.clear(input);
    await user.type(input, "Night drive{Enter}");
    expect(await screen.findByText("Night drive")).toBeInTheDocument();
  });
});
