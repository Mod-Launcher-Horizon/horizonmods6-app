import { act, render, screen, waitFor } from "@testing-library/react";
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
  for (const p of [one, two]) p.versions = [{ ...p.versions[0]!, rev: "1.0.0", status: "published", changelog: "First release." }];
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

it("a changelog that was typed and not sent is still there after a look at another mod", async () => {
  const { open } = await twoMods();
  await userEvent.click(screen.getByRole("tab", { name: /^Versions/ }));
  await userEvent.click(await screen.findByRole("button", { name: /changelog of 1\.0\.0/ }));
  const box = () => screen.queryByLabelText<HTMLTextAreaElement>("Changelog of 1.0.0");
  await userEvent.clear(box()!);
  await userEvent.type(box()!, "A careful new text");
  await open(/^Second Mod/);
  expect(box()).toBeNull();
  await open(/^Low Tide Traffic/);
  await userEvent.click(screen.getByRole("tab", { name: /^Versions/ }));
  expect(box()).toHaveValue("A careful new text");
  // given up: nothing is kept
  await userEvent.click(screen.getByRole("button", { name: "Cancel" }));
  await open(/^Second Mod/);
  await open(/^Low Tide Traffic/);
  await userEvent.click(screen.getByRole("tab", { name: /^Versions/ }));
  expect(box()).toBeNull();
});

it("a question about one mod goes away when a refresh puts another mod on screen", async () => {
  localStorage.setItem("hz.tour", "1");
  localStorage.setItem("hz.tour.workshop", "1");
  const backend = new MockBackend({ simulate: false, role: "creator" });
  await backend.account.signIn();
  const one = structuredClone((await backend.workshop.projects())[0]!);
  const two = { ...structuredClone(one), id: "p2", ident: "marlow/second", title: "Second Mod" };
  let list = [one];
  backend.workshop.projects = async () => structuredClone(list);
  render(<MemoryRouter initialEntries={["/workshop"]}><App backend={backend} /></MemoryRouter>);
  await userEvent.click(await screen.findByRole("button", { name: /^(Delete|Ask to delete)/ }));
  expect(screen.getByRole("dialog")).toHaveTextContent(one.title);
  list = [two, one]; // made on another computer, and listed first
  act(() => (backend as unknown as { emit(e: string, p: unknown): void }).emit("workshop", structuredClone(list)));
  await waitFor(() => expect(screen.getByRole("heading", { name: /Second Mod/ })).toBeInTheDocument());
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("a creator application that was typed is still there after a look at another screen", async () => {
  localStorage.setItem("hz.tour", "1");
  localStorage.setItem("hz.tour.workshop", "1");
  const backend = new MockBackend({ simulate: false, role: "user" });
  await backend.account.signIn();
  render(<MemoryRouter initialEntries={["/workshop"]}><App backend={backend} /></MemoryRouter>);
  const about = () => screen.findByLabelText<HTMLTextAreaElement>(/What do you make/);
  await userEvent.type(await about(), "Lighting for the coast, two packs so far");
  await userEvent.click(screen.getByRole("link", { name: "Garage" }));
  await userEvent.click(await screen.findByRole("link", { name: "Workshop" }));
  expect(await about()).toHaveValue("Lighting for the coast, two packs so far");
});
