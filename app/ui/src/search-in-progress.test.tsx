import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

beforeEach(() => localStorage.setItem("hz.tour", "1"));
/** Discover with everything loaded; from then on each search waits for `answer`. */
const open = async () => {
  const backend = new MockBackend({ simulate: false });
  const all = await backend.catalog.search({});
  const search = vi.spyOn(backend.catalog, "search").mockResolvedValue({ ...all, total: 8 });
  render(<MemoryRouter initialEntries={["/discover"]}><App backend={backend} /></MemoryRouter>);
  await screen.findByRole("region", { name: /^(All|More) mods$/ });
  let settle: { done(items: number): void; fail(): void } = { done: () => {}, fail: () => {} };
  search.mockImplementation(() => new Promise((ok, no) => { settle = { done: (n) => ok({ ...all, total: n, items: all.items.slice(0, n) }), fail: () => no(new Error("The server did not answer.")) }; }));
  return { search, done: (n: number) => act(async () => settle.done(n)), fail: () => act(async () => settle.fail()) };
};
const field = () => screen.getByRole("searchbox", { name: "Search mods" });

it("says that it is searching, not how many matched before", async () => {
  const { done } = await open();
  await userEvent.type(field(), "harbor");
  expect(await screen.findByText("Searching")).toHaveAttribute("role", "status");
  expect(screen.queryByText("8 mods")).toBeNull();
  expect(document.querySelector(".d-before")).toHaveAttribute("aria-busy", "true");
  await done(1);
  expect(await screen.findByText("1 mod")).toBeInTheDocument();
  expect(screen.queryByText("Searching")).toBeNull();
  expect(document.querySelector(".d-before")).toBeNull();
});

it("does not go on saying that nothing matches", async () => {
  const { search, done } = await open();
  await userEvent.type(field(), "zzz");
  await waitFor(() => expect(search).toHaveBeenLastCalledWith(expect.objectContaining({ q: "zzz" })));
  await done(0);
  expect(await screen.findByText("Nothing matches")).toBeInTheDocument();
  await userEvent.clear(field());
  await userEvent.type(field(), "coast");
  expect(await screen.findByText("Searching")).toBeInTheDocument();
  expect(screen.queryByText("Nothing matches")).toBeNull();
});

it("says that it is asking again after Try again", async () => {
  const { search, fail } = await open();
  await userEvent.type(field(), "harbor");
  await waitFor(() => expect(search).toHaveBeenLastCalledWith(expect.objectContaining({ q: "harbor" })));
  await fail();
  const again = await screen.findByRole("button", { name: "Try again" });
  expect(screen.queryByText("Asking again")).toBeNull();
  await userEvent.click(again);
  expect(await screen.findByText("Asking again")).toBeInTheDocument();
  await fail();
  expect(screen.queryByText("Asking again")).toBeNull();
});
