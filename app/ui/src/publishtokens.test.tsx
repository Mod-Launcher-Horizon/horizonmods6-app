import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { PublishTokens } from "./components/PublishTokens";
import { MockBackend } from "./ipc/mock";
import { createAppStore, StoreContext } from "./state/store";

const shell = (backend: MockBackend) => {
  const store = createAppStore(backend);
  render(<StoreContext.Provider value={{ store, backend }}><PublishTokens ident="marlow/low-tide-traffic" /></StoreContext.Provider>);
  return store;
};

describe("publish tokens", () => {
  it("shows a new token once, lists it without the token, and revokes it after asking", async () => {
    shell(new MockBackend({ simulate: false }));
    expect(await screen.findByText("No tokens.")).toBeInTheDocument();
    await userEvent.type(screen.getByLabelText("Token name"), "GitHub Actions");
    await userEvent.click(screen.getByRole("button", { name: "Make token" }));
    expect(await screen.findByLabelText("New publish token")).toHaveValue("hzp_example-token-shown-once");
    expect(screen.getByText(/not used yet/)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Done" }));
    expect(screen.queryByLabelText("New publish token")).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Revoke GitHub Actions" }));
    await userEvent.click(screen.getByRole("button", { name: "Revoke" }));
    expect(await screen.findByText("No tokens.")).toBeInTheDocument();
  });

  it("asks for the passkey when the server does, and makes the token on the retry", async () => {
    const backend = new MockBackend({ simulate: false });
    const make = backend.workshop.createToken;
    let tries = 0;
    backend.workshop.createToken = async (...args) => {
      if (tries++ === 0) throw new Error("Confirm with your passkey first.");
      return make(...args);
    };
    const store = shell(backend);
    await userEvent.type(await screen.findByLabelText("Token name"), "ci");
    await userEvent.click(screen.getByRole("button", { name: "Make token" }));
    expect(store.getState().passkeyAsk).not.toBeNull();
    await store.getState().passkeyAsk!.retry();
    expect(await screen.findByLabelText("New publish token")).toBeInTheDocument();
  });
});
