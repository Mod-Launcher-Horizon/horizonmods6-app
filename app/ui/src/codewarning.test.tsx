import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { InstallAsk } from "./components/InstallAsk";
import { MockBackend } from "./ipc/mock";
import { createAppStore, StoreContext } from "./state/store";

describe("installing a mod that runs a program", () => {
  it("says so first, and installs only after a yes", async () => {
    const backend = new MockBackend({ onboarded: true, simulate: false });
    const store = createAppStore(backend);
    const install = vi.spyOn(backend.catalog, "install");
    const page = await backend.catalog.detail("marlow/low-tide-traffic");
    vi.spyOn(backend.catalog, "detail").mockResolvedValue({ ...page, class: "plugin", needs: [], externalNeeds: undefined });
    const user = userEvent.setup();
    render(<StoreContext.Provider value={{ store, backend }}><InstallAsk /></StoreContext.Provider>);
    await store.getState().installFromCatalog("marlow/low-tide-traffic");
    expect(await screen.findByText(/with your game, so/)).toHaveTextContent("Low Tide Traffic");
    expect(install).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: /^Install/ }));
    await waitFor(() => expect(install).toHaveBeenCalledWith("marlow/low-tide-traffic"));
  });
});
