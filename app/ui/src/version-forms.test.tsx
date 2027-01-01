import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

/** Two own mods, each with a published 1.0.0. */
async function twoMods(status: "published" | "in_review") {
  localStorage.setItem("hz.tour", "1");
  localStorage.setItem("hz.tour.workshop", "1");
  const backend = new MockBackend({ simulate: false, role: "creator" });
  await backend.account.signIn();
  const one = (await backend.workshop.projects())[0]!;
  const two = { ...structuredClone(one), id: "p2", ident: "marlow/second", title: "Second Mod" };
  for (const p of [one, two]) p.versions = [{ ...p.versions[0]!, rev: "1.0.0", status: status }];
  backend.workshop.projects = async () => structuredClone([one, two]);
  render(<MemoryRouter initialEntries={["/workshop"]}><App backend={backend} /></MemoryRouter>);
  const open = async (name: RegExp) => userEvent.click(await screen.findByRole("button", { name }));
  await open(/^Low Tide Traffic/);
  return { backend, open };
}

describe("the forms of a version in the Workshop", () => {
  it("withdraw: does not move to another mod that has the same version number", async () => {
    const { backend, open } = await twoMods("published");
    const withdraw = vi.spyOn(backend.workshop, "withdrawVersion").mockResolvedValue(undefined as never);
    await userEvent.click(screen.getByRole("tab", { name: /^Versions/ }));
    await userEvent.click(await screen.findByRole("button", { name: "Withdraw 1.0.0…" }));
    await userEvent.type(screen.getByLabelText(/^Why withdraw 1.0.0/), "Crashes at the docks");
    await open(/^Second Mod/);
    expect(screen.queryByRole("button", { name: "Withdraw version" })).toBeNull();
    expect(screen.getByRole("button", { name: "Withdraw 1.0.0…" })).toBeInTheDocument();
    await open(/^Low Tide Traffic/);
    await userEvent.click(screen.getByRole("button", { name: "Withdraw version" }));
    expect(withdraw.mock.calls).toEqual([["marlow/low-tide-traffic", "1.0.0", "Crashes at the docks"]]);
  });

  it("delete: does not move either", async () => {
    const { open } = await twoMods("in_review");
    await userEvent.click(screen.getByRole("tab", { name: /^Versions/ }));
    await userEvent.click(await screen.findByRole("button", { name: "Delete 1.0.0…" }));
    await open(/^Second Mod/);
    expect(screen.queryByRole("button", { name: "Delete version" })).toBeNull();
  });
});
