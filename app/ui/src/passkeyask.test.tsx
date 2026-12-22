import { act as reactAct, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { PasskeyAsk } from "./components/PasskeyAsk";
import { MockBackend } from "./ipc/mock";
import { StoreContext, createAppStore } from "./state/store";

describe("an action that needs the passkey", () => {
  it("asks to confirm in the browser instead of showing an error, then runs the same action again", async () => {
    const backend = new MockBackend({ simulate: false });
    const store = createAppStore(backend);
    render(<StoreContext.Provider value={{ store, backend }}><PasskeyAsk /></StoreContext.Provider>);
    const open = vi.spyOn(backend.system, "openUrl");
    let tries = 0;
    const action = async () => { if (tries++ === 0) throw new Error("confirm with your passkey first"); return "done"; };
    await reactAct(async () => { expect(await store.getState().act(action, "Done")).toBeUndefined(); });
    expect(store.getState().toasts).toHaveLength(0); // no error toast: the dialog explains
    const dialog = await screen.findByRole("dialog", { name: "Confirm with your passkey" });
    await userEvent.click(within(dialog).getByRole("button", { name: "Confirm in the browser" }));
    await waitFor(() => expect(open).toHaveBeenCalledWith(expect.stringMatching(/\/stepup\?code=/)));
    expect(within(dialog).getByText(/Check that the website shows this number/)).toHaveTextContent("12 34");
    await userEvent.click(within(dialog).getByRole("button", { name: "I confirmed, continue" }));
    await waitFor(() => expect(tries).toBe(2));
    await waitFor(() => expect(store.getState().toasts.map((t) => t.text)).toEqual(["Done"]));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("shows no number when the server sends none", async () => {
    const backend = new MockBackend({ simulate: false });
    vi.spyOn(backend.account, "confirmCode").mockResolvedValue({ code: "c", match: null });
    const store = createAppStore(backend);
    render(<StoreContext.Provider value={{ store, backend }}><PasskeyAsk /></StoreContext.Provider>);
    const open = vi.spyOn(backend.system, "openUrl");
    await reactAct(async () => { store.setState({ passkeyAsk: { retry: async () => undefined } }); });
    const dialog = await screen.findByRole("dialog", { name: "Confirm with your passkey" });
    await userEvent.click(within(dialog).getByRole("button", { name: "Confirm in the browser" }));
    await waitFor(() => expect(open).toHaveBeenCalledWith(expect.stringMatching(/\/stepup\?code=c$/)));
    expect(within(dialog).queryByText(/Check that the website shows this number/)).toBeNull();
  });

  it("still shows other errors as toasts", async () => {
    const backend = new MockBackend({ simulate: false });
    const store = createAppStore(backend);
    await store.getState().act(async () => { throw new Error("Nope"); });
    expect(store.getState().toasts.map((t) => t.text)).toEqual(["Nope"]);
    expect(store.getState().passkeyAsk).toBeNull();
  });
});
