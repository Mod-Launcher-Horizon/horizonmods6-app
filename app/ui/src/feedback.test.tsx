import { MemoryRouter } from "react-router";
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
  render(<MemoryRouter><StoreContext.Provider value={{ store, backend }}><Feedback ident={ident} /></StoreContext.Provider></MemoryRouter>);
  return { backend, user: userEvent.setup() };
}

describe("ratings and comments", () => {
  it("ask a guest to sign in and keep the stars closed", async () => {
    await shown(PLAYED, false);
    expect(await screen.findByText("Sign in to rate, comment and report bugs.")).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "5 stars" })).toBeDisabled();
    expect(screen.queryByLabelText("Write a comment")).toBeNull();
  });

  it("say how many minutes are left before a player who has not played enough may rate", async () => {
    await shown(NOT_PLAYED, true);
    expect(await screen.findByText(/Play with this mod for 15 more minutes to rate it/)).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "3 stars" })).toBeDisabled();
  });

  it("show no stars to the person who made the mod (issue 70)", async () => {
    const backend = new MockBackend({ simulate: false });
    const store = createAppStore(backend);
    await backend.account.signIn();
    store.setState({ account: await backend.account.get() });
    vi.spyOn(backend.catalog, "rating").mockResolvedValue({ average: 4.5, count: 3, mine: null, minutes: 40, needed: 15, own: true });
    render(<MemoryRouter><StoreContext.Provider value={{ store, backend }}><Feedback ident={NOT_PLAYED} /></StoreContext.Provider></MemoryRouter>);
    expect(await screen.findByText(/This is your mod/)).toBeInTheDocument();
    expect(screen.queryByRole("radiogroup", { name: "Your rating" })).toBeNull();
    expect(screen.queryByText(/more minutes/)).toBeNull();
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

  it("let a player report someone else's comment, with a reason", async () => {
    const backend = new MockBackend({ simulate: false });
    (backend as unknown as { talk: Map<string, unknown[]> }).talk.set(PLAYED, [{ id: "c9", author: "someone", body: "rude words", createdAt: new Date().toISOString(), editedAt: null }]);
    const store = createAppStore(backend);
    await backend.account.signIn();
    store.setState({ account: await backend.account.get() });
    const spy = vi.spyOn(backend.catalog, "report");
    render(<MemoryRouter><StoreContext.Provider value={{ store, backend }}><Feedback ident={PLAYED} /></StoreContext.Provider></MemoryRouter>);
    const user = userEvent.setup();
    expect(screen.queryByRole("button", { name: "Delete" })).toBeNull();
    await user.click(await screen.findByRole("button", { name: "Report" }));
    await user.selectOptions(screen.getByLabelText("Reason"), "abuse");
    await user.click(screen.getByRole("button", { name: "Send report" }));
    await waitFor(() => expect(spy).toHaveBeenCalledWith("comment", "c9", "abuse", ""));
  });
  it("lets a signed-in player report the mod itself", async () => {
    const backend = new MockBackend({ simulate: false });
    const store = createAppStore(backend);
    await backend.account.signIn();
    store.setState({ account: await backend.account.get() });
    const spy = vi.spyOn(backend.catalog, "report");
    render(<MemoryRouter><StoreContext.Provider value={{ store, backend }}><Feedback ident={PLAYED} /></StoreContext.Provider></MemoryRouter>);
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Report this mod" }));
    await user.selectOptions(screen.getByLabelText("Reason"), "malware");
    await user.click(screen.getByRole("button", { name: "Send report" }));
    await waitFor(() => expect(spy).toHaveBeenCalledWith("mod", PLAYED, "malware", ""));
  });
});

describe("replies, likes, mentions and recommendations", () => {
  const talk = async () => {
    const got = await shown(PLAYED, true);
    await got.user.type(await screen.findByLabelText("Write a comment"), "Great mod");
    await got.user.click(screen.getByRole("button", { name: "Post" }));
    await screen.findByText("Great mod");
    return got;
  };

  it("likes a comment and takes the like back", async () => {
    const { user } = await talk();
    await user.click(screen.getByRole("button", { name: "Like, 0 so far" }));
    expect(await screen.findByRole("button", { name: "Like, 1 so far" })).toHaveAttribute("aria-pressed", "true");
    await user.click(screen.getByRole("button", { name: "Like, 1 so far" }));
    expect(await screen.findByRole("button", { name: "Like, 0 so far" })).toHaveAttribute("aria-pressed", "false");
  });

  it("replies under a comment, and marks a mention", async () => {
    const { user, backend } = await talk();
    const add = vi.spyOn(backend.catalog, "addComment");
    await user.click(screen.getByRole("button", { name: "Reply" }));
    await user.type(screen.getByLabelText("Your reply"), "hello @rook");
    await user.click(screen.getByRole("button", { name: "Send reply" }));
    expect(await screen.findByRole("link", { name: "@rook" })).toHaveAttribute("href", "#/creator/rook");
    expect(add).toHaveBeenCalledWith(PLAYED, "hello @rook", expect.any(String));
    expect(screen.queryByLabelText("Your reply")).toBeNull();
  });

  it("keeps comments to 500 characters", async () => {
    const { user } = await shown(PLAYED, true);
    await user.click(await screen.findByLabelText("Write a comment"));
    await user.paste("x".repeat(501));
    expect(screen.getByRole("button", { name: "Post" })).toBeDisabled();
    await user.keyboard("{Backspace}");
    expect(screen.getByRole("button", { name: "Post" })).toBeEnabled();
  });

  it("recommends a mod", async () => {
    const { user } = await shown(PLAYED, true);
    await user.click(await screen.findByRole("button", { name: "Recommend this mod" }));
    expect(await screen.findByRole("button", { name: "You recommend this" })).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByText("1 player recommends it")).toBeInTheDocument();
  });
});
