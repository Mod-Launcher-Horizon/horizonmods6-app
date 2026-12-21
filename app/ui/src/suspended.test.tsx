import { render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

describe("a suspended account (issue 40)", () => {
  it("is told on every screen, and the banner goes when the server lets it back", async () => {
    const backend = new MockBackend({ simulate: false });
    const get = vi.spyOn(backend.account, "get").mockResolvedValue({ kind: "member", handle: "newmaker", offlineUntil: null, suspended: true });
    render(<MemoryRouter initialEntries={["/"]}><App backend={backend} /></MemoryRouter>);
    expect(await screen.findByText(/This account is suspended/)).toBeInTheDocument();
    get.mockResolvedValue({ kind: "member", handle: "newmaker", offlineUntil: null, suspended: false });
    (backend as unknown as { emit(e: "account", p: unknown): void }).emit("account", { kind: "member", handle: "newmaker", offlineUntil: null, suspended: false });
    await waitFor(() => expect(screen.queryByText(/This account is suspended/)).toBeNull());
  });
});
