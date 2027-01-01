import { fireEvent, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { beforeEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

beforeEach(() => localStorage.setItem("hz.tour", "1"));
const open = async (creator: (real: MockBackend["catalog"]["creator"]) => MockBackend["catalog"]["creator"]) => {
  const backend = new MockBackend({ simulate: false });
  await backend.account.signIn();
  const real = backend.catalog.creator.bind(backend.catalog);
  vi.spyOn(backend.catalog, "creator").mockImplementation(creator(real));
  render(<MemoryRouter initialEntries={["/sign-in"]}><App backend={backend} /></MemoryRouter>);
  await screen.findByRole("tab", { name: /Mods/ });
};

it("says that the profile could not be read, not that nothing was published, and can try again", async () => {
  let down = true;
  await open((real) => async (h) => { if (down) throw new Error("The server did not answer."); return { ...(await real(h)), bio: "Night drives" }; });
  expect(await screen.findByText("Could not load your profile.")).toBeInTheDocument();
  expect(screen.queryByText(/You have not published a mod yet/)).toBeNull();
  // a line is there perhaps: adding one would write over it
  expect(screen.queryByText("Add a line about yourself.")).toBeNull();
  expect(screen.queryByRole("button", { name: "Add" })).toBeNull();
  down = false;
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  expect(await screen.findByText("Night drives")).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Edit" })).toBeInTheDocument();
  expect(screen.queryByText("Could not load your profile.")).toBeNull();
});

it("says nothing about the mods while the profile is on its way", async () => {
  await open(() => () => new Promise(() => undefined));
  await new Promise((r) => setTimeout(r, 200));
  expect(screen.queryByText(/You have not published a mod yet|Publishing is open to approved creators/)).toBeNull();
  expect(screen.queryByRole("button", { name: "Add" })).toBeNull();
});

it("a suspended account has no profile on the server: says so, and offers no second try", async () => {
  const backend = new MockBackend({ simulate: false });
  await backend.account.signIn();
  const account = await backend.account.get();
  vi.spyOn(backend.account, "get").mockResolvedValue({ ...account, suspended: true } as typeof account);
  vi.spyOn(backend.catalog, "creator").mockRejectedValue(new Error("no such person"));
  render(<MemoryRouter initialEntries={["/sign-in"]}><App backend={backend} /></MemoryRouter>);
  expect(await screen.findByText("Your profile is not shown while your account is suspended.")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
});
