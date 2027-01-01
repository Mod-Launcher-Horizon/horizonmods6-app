import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { expect, it } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

it("names the version that runs without the pin as the latest one, not a newer one that was revoked", async () => {
  const backend = new MockBackend({ simulate: false });
  // what the launcher answers for a pinned mod: the version in use first, the others newest first
  Object.assign((backend as unknown as { mods: { ident: string }[] }).mods.find((m) => m.ident === "kestrel/neon-pavement")!, { rev: "1.9.0", pinnedRev: "1.9.0", otherRevs: ["1.10.0", "1.2.0", "2.0.0"], latestRev: "1.10.0", revokedRevs: ["2.0.0"] });
  render(<MemoryRouter initialEntries={["/garage"]}><App backend={backend} /></MemoryRouter>);
  const user = userEvent.setup();
  await user.click((await screen.findAllByText("Neon Pavement"))[0]!);
  const version = await screen.findByLabelText("Version");
  expect([...version.querySelectorAll("option")].map((o) => o.textContent)).toEqual(["Latest installed (1.10.0)", "Pin 2.0.0 (revoked)", "Pin 1.10.0", "Pin 1.9.0", "Pin 1.2.0"]);
  expect(version).toHaveValue("1.9.0");
});
