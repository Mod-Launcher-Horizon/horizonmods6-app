import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

beforeEach(() => localStorage.setItem("hz.tour", "1"));
const open = async () => {
  const backend = new MockBackend({ simulate: false });
  await backend.account.signIn();
  render(<MemoryRouter initialEntries={["/sign-in"]}><App backend={backend} /></MemoryRouter>);
  await screen.findByRole("tab", { name: "Security" });
  return backend;
};
/** A call that answers when told to; a second one while it runs fails, as the server does once the first has ended the sign-in. */
const held = () => {
  let answer!: () => void;
  const call = vi.fn().mockReturnValueOnce(new Promise<void>((r) => { answer = () => r(); })).mockRejectedValue(new Error("Sign in again."));
  return { call, answer: () => act(async () => answer()) };
};

it("signing out everywhere, pressed twice, is done once and ends without an error", async () => {
  const backend = await open();
  const { call, answer } = held();
  backend.account.signOutEverywhere = call;
  const button = screen.getAllByRole("button", { name: "Sign out everywhere" })[0]!;
  fireEvent.click(button);
  fireEvent.click(button);
  await answer();
  expect(await screen.findByText("Signed out everywhere")).toBeInTheDocument();
  expect(call).toHaveBeenCalledTimes(1);
  expect(screen.queryByText("Sign in again.")).toBeNull();
});

it("two other sign-ins can be ended right after each other, each once", async () => {
  const backend = await open();
  const info = await backend.account.security();
  const other = { label: "Firefox/140", createdAt: "2026-12-01T10:00:00Z", lastSeen: "2026-12-02T10:00:00Z", current: false };
  backend.account.security = async () => ({ ...info, sessions: [{ ...other, id: "one" }, { ...other, id: "two" }] });
  const end = vi.fn(() => new Promise<void>(() => undefined));
  backend.account.endSession = end;
  fireEvent.click(screen.getByRole("tab", { name: "Security" }));
  const buttons = await screen.findAllByRole("button", { name: "End" });
  for (const b of [buttons[0]!, buttons[0]!, buttons[1]!]) fireEvent.click(b);
  await waitFor(() => expect(end.mock.calls).toEqual([["one"], ["two"]]));
});

it("the line under the name is saved once, and words typed meanwhile stay", async () => {
  const backend = await open();
  let answer!: (t: string) => void;
  const save = vi.fn(() => new Promise<string>((r) => { answer = r; }));
  backend.account.setBio = save;
  fireEvent.click(await screen.findByRole("button", { name: /^(Add|Edit)$/ }));
  const box = screen.getByLabelText("Your line");
  fireEvent.change(box, { target: { value: "first words" } });
  fireEvent.submit(box.closest("form")!);
  fireEvent.submit(box.closest("form")!);
  expect(save).toHaveBeenCalledTimes(1);
  fireEvent.change(box, { target: { value: "first words and more" } });
  await act(async () => answer("first words"));
  expect(screen.getByLabelText("Your line")).toHaveValue("first words and more");
  fireEvent.submit(box.closest("form")!);
  await act(async () => answer("first words and more"));
  expect(await screen.findByText("first words and more")).toBeInTheDocument();
  expect(screen.queryByLabelText("Your line")).toBeNull();
});
