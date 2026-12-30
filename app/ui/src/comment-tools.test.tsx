import { MemoryRouter } from "react-router";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { Feedback } from "./components/Feedback";
import { MockBackend } from "./ipc/mock";
import { StoreContext, createAppStore } from "./state/store";

async function shown(part: "comments" | "bugs") {
  const backend = new MockBackend({ simulate: false });
  const store = createAppStore(backend);
  await backend.account.signIn();
  const me = await backend.account.get();
  const mine = `${me.kind === "member" ? me.handle : ""}/my-mod`;
  await backend.catalog.addComment(mine, part === "bugs" ? "it crashes" : "rude words", undefined, part === "bugs", part === "bugs" ? "error 5 in the log" : undefined);
  store.setState({ account: { kind: "member", handle: me.kind === "member" ? me.handle : "", offlineUntil: null } });
  render(<MemoryRouter><StoreContext.Provider value={{ store, backend }}><Feedback ident={mine} part={part} /></StoreContext.Provider></MemoryRouter>);
  return { backend, user: userEvent.setup(), handle: me.kind === "member" ? me.handle : "" };
}

describe("a creator's comment tools", () => {
  it("pins a comment", async () => {
    const { user, handle } = await shown("comments");
    await user.click(await screen.findByRole("button", { name: `Pin: by ${handle}` }));
    expect(await screen.findByText("Pinned")).toBeInTheDocument();
  });
  it("shows a bug's log and gives the report a state", async () => {
    const { user, handle } = await shown("bugs");
    expect(await screen.findByText("error 5 in the log")).toBeInTheDocument();
    await user.selectOptions(screen.getByRole("combobox", { name: `Where it stands: report by ${handle}` }), "wontfix");
    expect(await screen.findAllByText("Won’t be fixed")).not.toHaveLength(0);
  });
});
