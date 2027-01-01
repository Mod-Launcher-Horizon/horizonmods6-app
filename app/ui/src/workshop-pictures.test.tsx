import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { expect, it, vi } from "vitest";
import { App } from "./App";
import { TOUR_KEY, WORKSHOP_TOUR_KEY } from "./components/Tour";
import { MockBackend } from "./ipc/mock";

it("says which pictures of the folder can't be used, and does not take them", async () => {
  localStorage.clear();
  for (const key of [TOUR_KEY, WORKSHOP_TOUR_KEY]) localStorage.setItem(key, "1"); // a tour opens on a first visit, and the first one leads away to Home
  const backend = new MockBackend({ simulate: false });
  const image = backend.workshop.image;
  vi.spyOn(backend.workshop, "image").mockImplementation((folder, path) => (path.endsWith("coast.png") ? Promise.reject(new Error("Screenshots must be PNG or JPEG files.")) : image(folder, path)));
  const user = userEvent.setup();
  render(<MemoryRouter initialEntries={["/workshop"]}><App backend={backend} /></MemoryRouter>);
  await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
  await user.click(await screen.findByRole("button", { name: "Choose folder" }));
  const tile = (name: RegExp) => screen.findByRole("button", { name });
  expect(await tile(/Screenshots must be PNG or JPEG files\..*coast\.png/)).toBeDisabled();
  const pier = await tile(/pier\.jpg/);
  expect(pier).toBeEnabled();
  await waitFor(() => expect(pier.querySelector("img")).not.toBeNull());
  fireEvent.error(pier.querySelector("img")!); // it has the first bytes of a picture, and no more
  expect(await tile(/This picture is damaged\..*pier\.jpg/)).toBeDisabled();
  // both files put right, and the same folder chosen again
  vi.mocked(backend.workshop.image).mockImplementation(image);
  await user.click(screen.getByRole("button", { name: "Choose folder" }));
  await waitFor(() => { for (const name of [/coast\.png/, /pier\.jpg/]) { const t = screen.getByRole("button", { name }); expect(t).toBeEnabled(); expect(t.querySelector("img")).not.toBeNull(); } });
}, 20_000);
