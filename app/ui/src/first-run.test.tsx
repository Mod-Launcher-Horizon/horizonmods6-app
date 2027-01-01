import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { describe, expect, it } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

const first = (change: (b: MockBackend) => void) => {
  const backend = new MockBackend({ simulate: false, onboarded: false });
  change(backend);
  render(<MemoryRouter initialEntries={["/onboarding"]}><App backend={backend} /></MemoryRouter>);
};
const next = async () => userEvent.click(await screen.findByRole("button", { name: "Next" }));

describe("the first run says why something did not work", () => {
  it("a sign-in", async () => {
    first((b) => { b.account.signIn = async () => { throw new Error("The sign-in was cancelled."); }; });
    await userEvent.click(await screen.findByRole("button", { name: "Sign in (optional)" }));
    expect(await screen.findByText("The sign-in was cancelled.")).toBeInTheDocument();
  });

  it("looking for the game again", async () => {
    first((b) => { b.game.rescan = async () => { throw new Error("The drive could not be read."); }; });
    await next();
    await userEvent.click(screen.getByRole("button", { name: "Look again" }));
    expect(await screen.findByText("The drive could not be read.")).toBeInTheDocument();
  });

  it("a save folder", async () => {
    first((b) => {
      b.system.pickFolder = async () => "C:/";
      b.saves.protect = async () => { throw new Error("That folder is too big to be a save folder."); };
    });
    await next();
    await next();
    await userEvent.click(await screen.findByRole("button", { name: "Choose save folder" }));
    expect(await screen.findByText("That folder is too big to be a save folder.")).toBeInTheDocument();
  });
});
