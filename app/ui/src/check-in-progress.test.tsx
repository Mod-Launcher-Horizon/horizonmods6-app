import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

it("Check now says that it is checking, until the answer is there", async () => {
  localStorage.setItem("hz.tour", "1");
  const backend = new MockBackend({ simulate: false });
  const found = await backend.updates.check();
  const check = vi.spyOn(backend.updates, "check").mockResolvedValue(found);
  render(<MemoryRouter initialEntries={["/updates"]}><App backend={backend} /></MemoryRouter>);
  await screen.findByText(/ready to install/);
  expect(screen.queryByText("Checking again…")).toBeNull();
  let done = () => {}, fail = () => {};
  check.mockImplementation(() => new Promise((ok, no) => { done = () => ok(found); fail = () => no(new Error("No connection.")); }));
  const button = screen.getByRole("button", { name: "Check now" });
  await userEvent.click(button);
  expect(await screen.findByText("Checking again…")).toHaveAttribute("role", "status");
  await act(async () => done());
  expect(screen.queryByText("Checking again…")).toBeNull();
  await userEvent.click(button);
  await screen.findByText("Checking again…");
  await act(async () => fail());
  expect(screen.queryByText("Checking again…")).toBeNull();
  expect(screen.getByText(/^Could not check for updates/)).toBeInTheDocument();
  // an answer that is there at once is not followed by a late "Checking"
  check.mockResolvedValue(found);
  await userEvent.click(button);
  await act(async () => { await new Promise((r) => setTimeout(r, 400)); });
  expect(screen.queryByText("Checking again…")).toBeNull();
});
