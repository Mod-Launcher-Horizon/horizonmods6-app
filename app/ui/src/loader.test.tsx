import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { ModSummary } from "@horizon/contracts";
import { LoaderPicker } from "./components/LoaderPicker";
import { MockBackend } from "./ipc/mock";
import { StoreContext, createAppStore } from "./state/store";

const LOADER: ModSummary = { ident: "nova/loader", title: "Nova Loader", blurb: "Launcher and mod loader by Nova.", class: "hook", topics: [], owner: "nova", latestRev: "1.0.0", builds: ["1.0.2.1"], installs: 3, rating: null, nsfw: false, cover: null };

function shown(items: ModSummary[]) {
  const backend = new MockBackend({ simulate: false });
  vi.spyOn(backend.catalog, "search").mockResolvedValue({ items, total: items.length, facets: { class: [], topic: [] } });
  const store = createAppStore(backend);
  const onClose = vi.fn();
  render(<StoreContext.Provider value={{ store, backend }}><LoaderPicker onClose={onClose} /></StoreContext.Provider>);
  return { backend, onClose, user: userEvent.setup() };
}

describe("mod loader picker", () => {
  it("asks only for loaders (class hook) and says so when none is published", async () => {
    const { backend } = shown([]);
    expect(await screen.findByText(/No mod loaders are published yet/)).toBeInTheDocument();
    expect(backend.catalog.search).toHaveBeenCalledWith(expect.objectContaining({ class: "hook" }));
  });

  it("installs the chosen loader and switches it on when the download is done", async () => {
    const { backend, user } = shown([LOADER]);
    const install = vi.spyOn(backend.catalog, "install").mockResolvedValue({ id: "t1", ident: "nova/loader", rev: "1.0.0", state: "queued", bytesDone: 0, bytesTotal: 1, bytesPerSec: 0, error: null });
    const enable = vi.spyOn(backend.library, "setEnabled").mockResolvedValue(undefined);
    await user.click(await screen.findByRole("button", { name: "Install" }));
    expect(install).toHaveBeenCalledWith("nova/loader");
    expect(await screen.findByRole("button", { name: "Installing" })).toBeDisabled();
    expect(enable).not.toHaveBeenCalled();
    const handlers = (backend as unknown as { handlers: { transfers: Set<(l: unknown[]) => void> } }).handlers.transfers;
    act(() => handlers.forEach((h) => h([{ id: "t1", ident: "nova/loader", rev: "1.0.0", state: "done", bytesDone: 1, bytesTotal: 1, bytesPerSec: 0, error: null }])));
    await waitFor(() => expect(enable).toHaveBeenCalledWith("nova/loader", true));
    expect(await screen.findByText("Installed and switched on")).toBeInTheDocument();
  });

  it("can be closed without choosing", async () => {
    const { onClose, user } = shown([LOADER]);
    await user.click(await screen.findByRole("button", { name: "Not now" }));
    expect(onClose).toHaveBeenCalled();
  });
});
