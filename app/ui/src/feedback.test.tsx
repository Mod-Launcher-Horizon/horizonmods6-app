import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { Feedback } from "./components/Feedback";
import { MockBackend } from "./ipc/mock";
import { StoreContext, createAppStore } from "./state/store";

const PLAYED = "rook-garage/salt-and-chrome"; // the mock gives this one 20 minutes
const NOT_PLAYED = "marlow/low-tide-traffic";

async function shown(ident: string, signedIn: boolean) {
  const backend = new MockBackend({ simulate: false });
  const store = createAppStore(backend);
  if (signedIn) await backend.account.signIn();
  store.setState({ account: await backend.account.get() });
  render(<StoreContext.Provider value={{ store, backend }}><Feedback ident={ident} /></StoreContext.Provider>);
  return { backend, user: userEvent.setup() };
}

describe("ratings and comments", () => {
  it("ask a guest to sign in and keep the stars closed", async () => {
    await shown(PLAYED, false);
    expect(await screen.findByText("Sign in to rate and comment.")).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "5 stars" })).toBeDisabled();
    expect(screen.queryByLabelText("Write a comment")).toBeNull();
  });

  it("say how many minutes are left before a player who has not played enough may rate", async () => {
    await shown(NOT_PLAYED, true);
    expect(await screen.findByText(/Play with this mod for 15 more minutes to rate it/)).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "3 stars" })).toBeDisabled();
  });

  it("let a player who has played rate, and show the choice", async () => {
    const { backend, user } = await shown(PLAYED, true);
    const four = await screen.findByRole("radio", { name: "4 stars" });
    await waitFor(() => expect(four).toBeEnabled());
    await user.click(four);
    await waitFor(() => expect(screen.getByRole("radio", { name: "4 stars" })).toHaveAttribute("aria-checked", "true"));
    expect((await backend.catalog.rating(PLAYED)).mine).toBe(4);
  });

  it("post a comment as plain text, and delete it", async () => {
    const { user } = await shown(PLAYED, true);
    await user.type(await screen.findByLabelText("Write a comment"), "<b>nice</b> pack");
    await user.click(screen.getByRole("button", { name: "Post" }));
    expect(await screen.findByText("<b>nice</b> pack")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Delete" }));
    await waitFor(() => expect(screen.queryByText("<b>nice</b> pack")).toBeNull());
  });

  it("let a player change their own comment, which then shows as edited", async () => {
    const { user } = await shown(PLAYED, true);
    await user.type(await screen.findByLabelText("Write a comment"), "first words");
    await user.click(screen.getByRole("button", { name: "Post" }));
    await user.click(await screen.findByRole("button", { name: "Edit" }));
    const box = screen.getByLabelText("Edit your comment");
    await user.clear(box);
    await user.type(box, "better words");
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByText("better words")).toBeInTheDocument();
    expect(screen.queryByText("first words")).toBeNull();
    expect(screen.getByText(/\(edited\)/)).toBeInTheDocument();
  });

  it("let staff delete someone else's comment, and nobody else", async () => {
    const seed = (b: MockBackend) => (b as unknown as { talk: Map<string, unknown[]> }).talk.set(PLAYED, [{ id: "c9", author: "someone", body: "rude words", createdAt: new Date().toISOString(), editedAt: null }]);
    const plain = new MockBackend({ simulate: false });
    seed(plain);
    const store = createAppStore(plain);
    await plain.account.signIn();
    store.setState({ account: await plain.account.get() });
    const first = render(<StoreContext.Provider value={{ store, backend: plain }}><Feedback ident={PLAYED} /></StoreContext.Provider>);
    expect(await screen.findByText("rude words")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Delete" })).toBeNull();
    first.unmount();

    const mod = new MockBackend({ simulate: false, role: "staff", level: "admin" });
    seed(mod);
    const store2 = createAppStore(mod);
    await mod.account.signIn();
    store2.setState({ account: await mod.account.get() });
    render(<StoreContext.Provider value={{ store: store2, backend: mod }}><Feedback ident={PLAYED} /></StoreContext.Provider>);
    await userEvent.click(await screen.findByRole("button", { name: "Delete" }));
    await waitFor(() => expect(screen.queryByText("rude words")).toBeNull());
  });

  it("let a player report someone else's comment, with a reason", async () => {
    const backend = new MockBackend({ simulate: false });
    (backend as unknown as { talk: Map<string, unknown[]> }).talk.set(PLAYED, [{ id: "c9", author: "someone", body: "rude words", createdAt: new Date().toISOString(), editedAt: null }]);
    const store = createAppStore(backend);
    await backend.account.signIn();
    store.setState({ account: await backend.account.get() });
    const spy = vi.spyOn(backend.catalog, "report");
    render(<StoreContext.Provider value={{ store, backend }}><Feedback ident={PLAYED} /></StoreContext.Provider>);
    const user = userEvent.setup();
    expect(screen.queryByRole("button", { name: "Delete" })).toBeNull();
    await user.click(await screen.findByRole("button", { name: "Report" }));
    await user.selectOptions(screen.getByLabelText("Reason"), "abuse");
    await user.click(screen.getByRole("button", { name: "Send report" }));
    await waitFor(() => expect(spy).toHaveBeenCalledWith("comment", "c9", "abuse", ""));
  });
});
