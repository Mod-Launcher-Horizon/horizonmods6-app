import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { expect, it } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

it("names the mods a bulk uninstall removes, above all those a search hides", async () => {
  const user = userEvent.setup();
  render(<MemoryRouter initialEntries={["/garage"]}><App backend={new MockBackend()} /></MemoryRouter>);
  await user.click(await screen.findByRole("checkbox", { name: "Select Dockside Radio" }));
  await user.click(screen.getByRole("checkbox", { name: "Select Neon Pavement" }));
  const bar = screen.getByRole("group", { name: "Bulk actions" });
  expect(bar).toHaveTextContent(/^2 selected(?!,)/);

  await user.type(screen.getByRole("searchbox", { name: "Search the Garage" }), "neon");
  expect(bar).toHaveTextContent("2 selected, 1 of them not in the list below");
  await user.click(within(bar).getByRole("button", { name: "Uninstall" }));
  const names = within(screen.getByRole("dialog", { name: "Uninstall 2 mods?" })).getAllByRole("listitem").map((li) => li.textContent);
  expect(names).toEqual([expect.stringMatching(/^Dockside Radio .*not in the list right now/), expect.stringMatching(/^Neon Pavement (?!.*not in the list)/)]);
});
