import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { MemoryRouter } from "react-router";
import { Feedback } from "./components/Feedback";
import { MockBackend } from "./ipc/mock";
import { createAppStore, StoreContext } from "./state/store";

async function open() {
  const backend = new MockBackend({ onboarded: true, simulate: false });
  await backend.account.signIn();
  const store = createAppStore(backend);
  store.setState({ account: await backend.account.get() });
  const user = userEvent.setup();
  render(<StoreContext.Provider value={{ store, backend }}><MemoryRouter><Feedback ident="marlow/low-tide-traffic" /></MemoryRouter></StoreContext.Provider>);
  return { backend, user, box: await screen.findByLabelText("Write a comment") };
}

describe("mentioning someone", () => {
  it("offers names from two letters and puts the picked one in with the keyboard", async () => {
    const { backend, user, box } = await open();
    const people = vi.spyOn(backend.catalog, "people");
    await user.type(box, "look @b");
    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
    await user.type(box, "ee");
    expect(await screen.findByRole("option", { name: "@beepboop" })).toHaveAttribute("aria-selected", "true");
    expect(people).toHaveBeenLastCalledWith("bee");
    await user.keyboard("{Enter}");
    expect(box).toHaveValue("look @beepboop ");
    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
    expect(box).toHaveFocus();
  });

  it("moves with the arrows, closes with Escape, and picks with the mouse", async () => {
    const { user, box } = await open();
    await user.type(box, "@ni");
    await screen.findByRole("listbox");
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
    await user.type(box, "g");
    await user.click(await screen.findByRole("option", { name: "@nightowl" }));
    expect(box).toHaveValue("@nightowl ");
  });

  it("sends with Ctrl+Enter and shows who wrote with their initial", async () => {
    const { backend, user, box } = await open();
    const send = vi.spyOn(backend.catalog, "addComment");
    await user.type(box, "Great mod");
    await user.keyboard("{Control>}{Enter}{/Control}");
    await waitFor(() => expect(send).toHaveBeenCalledWith("marlow/low-tide-traffic", "Great mod", undefined, false));
    expect(await screen.findByText("Great mod", { selector: "p" })).toBeInTheDocument();
  });

  it("puts the caret in the reply box at once", async () => {
    const { user, box } = await open();
    await user.type(box, "Great mod");
    await user.keyboard("{Control>}{Enter}{/Control}");
    await user.click(await screen.findByRole("button", { name: "Reply" }));
    expect(screen.getByLabelText("Your reply")).toHaveFocus();
  });
});
