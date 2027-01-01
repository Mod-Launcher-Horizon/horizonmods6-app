import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

const SWITCH = "Show adult content in Discover";
const fresh = async () => { const backend = new MockBackend({ simulate: false }); await backend.account.signIn(); return backend; };
const open = (backend: MockBackend) => render(<MemoryRouter initialEntries={["/settings"]}><App backend={backend} /></MemoryRouter>);
beforeEach(() => localStorage.setItem("hz.tour", "1"));

it("the 18+ setting says when the account could not be checked, and can be tried again", async () => {
  const backend = await fresh();
  const age = vi.spyOn(backend.account, "age").mockRejectedValue(new Error("No connection."));
  open(backend);
  expect(await screen.findByText(/^Your account could not be checked/)).toBeInTheDocument();
  expect(screen.getByRole("switch", { name: SWITCH })).toBeDisabled();
  age.mockResolvedValue({ adult: false, birthSet: false });
  await userEvent.click(screen.getByRole("button", { name: "Check my account again" }));
  await waitFor(() => expect(screen.getByRole("switch", { name: SWITCH })).toBeEnabled());
  expect(screen.queryByRole("button", { name: "Check my account again" })).toBeNull();
});

it("it, and the notifications, are asked for again once the connection is back", async () => {
  const backend = await fresh();
  const age = vi.spyOn(backend.account, "age").mockRejectedValue(new Error("No connection."));
  const level = vi.spyOn(backend.catalog, "noticeLevel").mockRejectedValue(new Error("No connection."));
  open(backend);
  const list = await screen.findByRole("switch", { name: SWITCH });
  await act(async () => backend.emit("online", false));
  age.mockResolvedValue({ adult: true, birthSet: true });
  level.mockResolvedValue({ level: "all" });
  await act(async () => backend.emit("online", true));
  await waitFor(() => expect(list).toBeEnabled());
  expect(await screen.findByRole("heading", { name: "Notifications" })).toBeInTheDocument();
  // and losing the connection again takes neither away
  level.mockRejectedValue(new Error("No connection."));
  await act(async () => backend.emit("online", false));
  expect(list).toBeEnabled();
  expect(screen.getByRole("heading", { name: "Notifications" })).toBeInTheDocument();
});

it("the date of birth is sent once, however often Save is pressed", async () => {
  const backend = await fresh();
  let answer = () => {};
  const set = vi.spyOn(backend.account, "setBirth").mockImplementation(() => new Promise((done) => { answer = () => done({ adult: true, birthSet: true }); }));
  vi.spyOn(backend.account, "age").mockResolvedValue({ adult: false, birthSet: false });
  open(backend);
  const list = await screen.findByRole("switch", { name: SWITCH });
  await waitFor(() => expect(list).toBeEnabled());
  await userEvent.click(list);
  const ask = within(await screen.findByRole("dialog", { name: "When were you born?" }));
  await userEvent.selectOptions(ask.getByLabelText("Month"), "3");
  await userEvent.type(ask.getByLabelText("Year"), "1990{Enter}{Enter}");
  await userEvent.click(ask.getByRole("button", { name: "Save" }));
  expect(set).toHaveBeenCalledTimes(1);
  await act(async () => answer());
  expect(screen.queryByRole("dialog")).toBeNull();
});
