import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { beforeEach, expect, it } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

beforeEach(() => localStorage.setItem("hz.tour", "1"));
const open = async () => {
  const backend = new MockBackend({ simulate: false });
  await backend.account.signIn();
  render(<MemoryRouter initialEntries={["/garage", "/loadouts"]}><App backend={backend} /></MemoryRouter>);
  await screen.findByRole("heading", { level: 1, name: "Loadouts" });
  await userEvent.click(screen.getByRole("button", { name: /^Notifications/ }));
  await screen.findByRole("dialog", { name: "Notifications" });
};
const list = () => screen.queryByRole("dialog", { name: "Notifications" });

it("the notifications close when another page opens", async () => {
  await open();
  await userEvent.keyboard("{Alt>}{ArrowLeft}{/Alt}");
  await screen.findByRole("heading", { level: 1, name: "Garage" });
  await waitFor(() => expect(list()).toBeNull());
});

it("Escape closes them and leaves the focus on the bell", async () => {
  await open();
  await userEvent.tab();
  expect(list()).toContainElement(document.activeElement as HTMLElement);
  await userEvent.keyboard("{Escape}");
  expect(list()).toBeNull();
  expect(screen.getByRole("button", { name: /^Notifications/ })).toHaveFocus();
});

it("Escape does not take the focus away from where the person went on", async () => {
  await open();
  const field = screen.getByPlaceholderText("New loadout name");
  act(() => field.focus());
  await userEvent.keyboard("{Escape}");
  expect(list()).toBeNull();
  expect(field).toHaveFocus();
});
