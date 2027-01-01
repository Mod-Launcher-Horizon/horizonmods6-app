import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { expect, it } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

/** Two own mods, each with a published 1.0.0. */
async function twoMods() {
  localStorage.setItem("hz.tour", "1");
  localStorage.setItem("hz.tour.workshop", "1");
  const backend = new MockBackend({ simulate: false, role: "creator" });
  await backend.account.signIn();
  const one = (await backend.workshop.projects())[0]!;
  const two = { ...structuredClone(one), id: "p2", ident: "marlow/second", title: "Second Mod" };
  for (const p of [one, two]) p.versions = [{ ...p.versions[0]!, rev: "1.0.0", status: "published" }];
  backend.workshop.projects = async () => structuredClone([one, two]);
  render(<MemoryRouter initialEntries={["/workshop"]}><App backend={backend} /></MemoryRouter>);
  const open = async (name: RegExp) => userEvent.click(await screen.findByRole("button", { name }));
  await open(/^Low Tide Traffic/);
  return { backend, open };
}

it("a mod page text that was typed and not sent is still there after a look at another mod and another screen", async () => {
  const { open } = await twoMods();
  await userEvent.click(screen.getByRole("tab", { name: /^Page text/ }));
  const box = () => screen.getByLabelText<HTMLTextAreaElement>("Text of the mod page");
  const before = box().value;
  await userEvent.clear(box());
  await userEvent.type(box(), "A long new description");
  await open(/^Second Mod/);
  expect(box().value).not.toBe("A long new description");
  await userEvent.click(screen.getByRole("link", { name: "Garage" }));
  await userEvent.click(await screen.findByRole("link", { name: "Workshop" }));
  await open(/^Low Tide Traffic/);
  await userEvent.click(screen.getByRole("tab", { name: /^Page text/ }));
  expect(box()).toHaveValue("A long new description");
  // sent: nothing is kept any more
  await userEvent.click(screen.getByRole("button", { name: /^(Send for review|Save text)$/ }));
  await userEvent.click(screen.getByRole("link", { name: "Garage" }));
  await userEvent.click(await screen.findByRole("link", { name: "Workshop" }));
  await open(/^Low Tide Traffic/);
  await userEvent.click(screen.getByRole("tab", { name: /^Page text/ }));
  expect(before).not.toBe("A long new description");
  expect(screen.getByRole("button", { name: /^(Send for review|Save text)$/ })).toBeDisabled();
});
