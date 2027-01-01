import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter, useNavigate, type NavigateFunction } from "react-router";
import { expect, it } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

it("closes a mod opened by a link when going back to the list, and opens it again going forward", async () => {
  const backend = new MockBackend({ simulate: false });
  const [mod, other] = (await backend.catalog.search({})).items;
  let go!: NavigateFunction;
  const Hold = () => { go = useNavigate(); return null; };
  render(<MemoryRouter initialEntries={["/discover"]}><Hold /><App backend={backend} /></MemoryRouter>);
  await screen.findByRole("heading", { name: "Discover" });
  act(() => void go(`/discover?mod=${mod!.ident}`));
  expect(await screen.findByRole("dialog", { name: "Mod details" })).toBeInTheDocument();
  await userEvent.click(screen.getByRole("button", { name: "Back" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Mod details" })).toBeNull());
  act(() => void go(1));
  expect(await screen.findByRole("dialog", { name: "Mod details" })).toBeInTheDocument();
  act(() => void go(`/discover?mod=${other!.ident}`));
  expect(await screen.findByRole("heading", { name: other!.title })).toBeInTheDocument();
}, 20_000);
