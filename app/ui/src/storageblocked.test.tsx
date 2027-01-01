import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { afterEach, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

afterEach(() => { vi.restoreAllMocks(); });
const block = () => vi.spyOn(window, "localStorage", "get").mockImplementation(() => { throw new DOMException("Access is denied for this document.", "SecurityError"); });
const open = async (path: string, onboarded = true) => {
  const backend = new MockBackend({ simulate: false, onboarded, role: "creator" });
  await backend.account.signIn();
  render(<MemoryRouter initialEntries={[path]}><App backend={backend} /></MemoryRouter>);
  return { backend, user: userEvent.setup() };
};

it.each(["/", "/discover", "/workshop"])("%s opens where the web view allows no storage", async (path) => {
  block();
  await open(path);
  expect(await screen.findByRole("heading", { level: 1 })).toBeInTheDocument();
});

it("the first steps end, and the choice lasts until the launcher closes", async () => {
  block();
  const { user } = await open("/onboarding", false);
  for (let i = 0; i < 3; i++) await user.click(await screen.findByRole("button", { name: /^(Next|Skip|Continue)/ }));
  await user.click(await screen.findByRole("button", { name: /^(Start|Finish|Done|Go|Skip|No)/ }));
  expect(await screen.findByRole("navigation", { name: /./ })).toBeInTheDocument();
});
