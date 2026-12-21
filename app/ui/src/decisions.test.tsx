import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { describe, expect, it, vi } from "vitest";
import { DecisionsPanel } from "./components/DecisionsPanel";
import { MockBackend } from "./ipc/mock";
import { SignInPanel } from "./screens/SignIn";
import { StoreContext, createAppStore } from "./state/store";

async function show(node: React.ReactNode, prepare?: (b: MockBackend) => void) {
  const backend = new MockBackend({ onboarded: true, simulate: false, role: "creator" });
  await backend.account.signIn();
  prepare?.(backend);
  const store = createAppStore(backend);
  await store.getState().refresh();
  render(<StoreContext.Provider value={{ store, backend }}><MemoryRouter>{node}</MemoryRouter></StoreContext.Provider>);
  return { user: userEvent.setup(), backend };
}
const decided = (b: MockBackend) => { b.decided = [{ kind: "action", ref: "a1", what: "Your bio was removed", reason: "Rude", at: "2026-12-20T10:00:00Z", appeal: null }]; };

describe("decisions of the team about you (issue 147)", () => {
  it("can be asked about once, and show that they were", async () => {
    const { user, backend } = await show(<SignInPanel />, decided);
    await user.click(await screen.findByRole("tab", { name: "Decisions" }));
    expect(await screen.findByText("Your bio was removed")).toBeInTheDocument();
    expect(screen.getByText(/Rude/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: /Ask for another look/ }));
    const send = screen.getByRole("button", { name: "Send" });
    await user.type(screen.getByRole("textbox"), "too short");
    expect(send).toBeDisabled();
    await user.type(screen.getByRole("textbox"), ", it was a joke");
    await user.click(send);
    expect(await screen.findByText("Waiting for an answer")).toBeInTheDocument();
    expect(backend.decided[0]!.appeal?.text).toBe("too short, it was a joke");
    expect(screen.queryByRole("button", { name: /Ask for another look/ })).toBeNull();
  });

  it("keep the answer readable", async () => {
    await show(<DecisionsPanel suspended={false} />, (b) => { decided(b); b.decided[0]!.appeal = { text: "Please look again", at: "2026-12-20T11:00:00Z", status: "kept", answer: "It insulted a player.", answeredAt: "2026-12-21T10:00:00Z" }; });
    expect(await screen.findByText(/It insulted a player/)).toBeInTheDocument();
    expect(screen.getByText("It stays")).toBeInTheDocument();
  });

  it("say when there is nothing, when they can't load, and where a suspended person asks", async () => {
    const { user, backend } = await show(<DecisionsPanel suspended={false} />, (b) => { vi.spyOn(b.account, "decisions").mockRejectedValueOnce(new Error("offline")); });
    await user.click(await screen.findByRole("button", { name: "Try again" }));
    expect(await screen.findByText(/made no decisions about you/)).toBeInTheDocument();
    expect(backend.account.decisions).toHaveBeenCalledTimes(2);
    await show(<DecisionsPanel suspended />);
    expect(screen.getByText(/sign out and sign in again/)).toBeInTheDocument();
  });
});
