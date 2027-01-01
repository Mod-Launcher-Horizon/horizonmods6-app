import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

beforeEach(() => localStorage.setItem("hz.tour", "1"));
const f5 = () => act(async () => { fireEvent.keyDown(document.body, { key: "F5" }); });
const at = async (path: string, member = false) => {
  const backend = new MockBackend({ simulate: false });
  if (member) await backend.account.signIn();
  const view = render(<MemoryRouter initialEntries={[path]}><App backend={backend} /></MemoryRouter>);
  await screen.findByRole("heading", { level: 1 });
  return { backend, view };
};

it.each([
  ["/", "catalog", "notes"], ["/discover", "catalog", "search"], ["/bundles", "catalog", "bundles"], ["/creator/nova_ridge", "catalog", "creator"], ["/loadouts", "loadouts", "shared"],
  ["/updates", "updates", "check"], ["/sign-in", "catalog", "creator"], ["/sign-in", "catalog", "following"], ["/settings", "saves", "get"],
] as const)("F5 on %s asks again for %s.%s", async (path, area, name) => {
  const { backend } = await at(path, true);
  await act(async () => { await new Promise((r) => setTimeout(r, 300)); });
  const asked = vi.spyOn(backend[area] as unknown as Record<string, () => Promise<unknown>>, name);
  await f5();
  await waitFor(() => expect(asked).toHaveBeenCalled());
});

it("F5 keeps what is typed and shows the new answer", async () => {
  const { backend } = await at("/creator/nova_ridge", true);
  const real = await backend.catalog.creator("nova_ridge");
  vi.spyOn(backend.catalog, "creator").mockResolvedValue({ ...real, bio: "A new line about me" });
  fireEvent.click(await screen.findByRole("button", { name: "Report" }));
  const box = (await screen.findAllByRole("textbox")).at(-1)!;
  fireEvent.change(box, { target: { value: "half a report" } });
  await f5();
  expect(await screen.findByText("A new line about me")).toBeInTheDocument();
  expect(box).toBeInTheDocument();
  expect(box).toHaveValue("half a report");
});

it("F5 that fails says so and leaves the page", async () => {
  const { backend } = await at("/garage");
  vi.spyOn(backend.library, "list").mockRejectedValue(new Error("The library is busy."));
  await f5();
  expect(await screen.findByText("Could not refresh: The library is busy.")).toBeInTheDocument();
  expect(screen.getByRole("heading", { level: 1 })).toBeInTheDocument();
});
