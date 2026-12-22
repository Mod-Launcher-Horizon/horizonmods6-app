import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { expect, it, vi } from "vitest";
import { App } from "./App";
import type { LibraryMod } from "./ipc/contract";
import { MockBackend } from "./ipc/mock";
import { dependentsFirst } from "./screens/Garage";

const mod = (ident: string, needs: string[] = []) => ({ ident, needs, enabled: true }) as LibraryMod;

it("switches a group off with the mods that need another one first, loops included", () => {
  expect(dependentsFirst(["a/lib", "a/app", "a/top"], [mod("a/lib"), mod("a/app", ["a/lib"]), mod("a/top", ["a/app"])])).toEqual(["a/top", "a/app", "a/lib"]);
  expect(dependentsFirst(["a/one", "a/two"], [mod("a/one", ["a/two"]), mod("a/two", ["a/one"])])).toHaveLength(2);
});

it("offers the choices of a choice option", async () => {
  const backend = new MockBackend({ simulate: false });
  const list = await backend.library.list();
  vi.spyOn(backend.library, "list").mockResolvedValue(list.map((m, i) => (i === 0 ? { ...m, tunables: [{ key: "tone", label: "Tone", kind: "choice" as const, value: "warm", choices: ["warm", "cold"] }] } : m)));
  const set = vi.spyOn(backend.library, "setTunable").mockResolvedValue();
  const user = userEvent.setup();
  render(<MemoryRouter initialEntries={["/garage"]}><App backend={backend} /></MemoryRouter>);
  await user.click((await screen.findAllByRole("button", { name: new RegExp(list[0]!.title) })).find((b) => b.className === "row-link")!);
  await user.selectOptions(await screen.findByLabelText("Tone"), "cold");
  await waitFor(() => expect(set).toHaveBeenCalledWith(list[0]!.ident, "tone", "cold"));
});

it("says why the changes cannot be previewed", async () => {
  const backend = new MockBackend({ simulate: false });
  vi.spyOn(backend.apply, "preview").mockRejectedValue(new Error("a/app needs a/lib, which is not switched on."));
  const user = userEvent.setup();
  render(<MemoryRouter initialEntries={["/"]}><App backend={backend} /></MemoryRouter>);
  await user.click(await screen.findByRole("button", { name: "Preview changes" }));
  expect(await screen.findByText(/a\/app needs a\/lib/)).toBeTruthy();
});
