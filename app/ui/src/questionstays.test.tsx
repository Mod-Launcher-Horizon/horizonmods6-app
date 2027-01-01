import { fireEvent, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { expect, it } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

it("a double click on Delete leaves the question open, a click beside it closes it", async () => {
  render(<MemoryRouter initialEntries={["/loadouts"]}><App backend={new MockBackend({ simulate: false })} /></MemoryRouter>);
  fireEvent.click((await screen.findAllByRole("button", { name: /^Delete/ }))[0]!);
  const beside = (await screen.findByRole("dialog")).parentElement!;
  fireEvent.mouseDown(beside, { detail: 2 }); // the second click of the two: the question is under the mouse by now
  expect(screen.getByRole("dialog")).toBeInTheDocument();
  fireEvent.mouseDown(beside, { detail: 1 });
  expect(screen.queryByRole("dialog")).toBeNull();
});
