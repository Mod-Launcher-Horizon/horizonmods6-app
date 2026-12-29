import { MemoryRouter } from "react-router";
import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { Feedback } from "./components/Feedback";
import { MockBackend } from "./ipc/mock";
import { createAppStore, StoreContext } from "./state/store";

describe("comments the creator closed", () => {
  it("shows what was written and takes nothing new", async () => {
    const backend = new MockBackend({ simulate: false });
    vi.spyOn(backend.catalog, "comments").mockResolvedValue({ items: [{ id: "c1", author: "ann", body: "Nice", createdAt: "2026-12-01T10:00:00Z", editedAt: null, likes: 0, liked: false }], next: null, closed: true });
    const store = createAppStore(backend);
    store.setState({ account: { kind: "member", handle: "bob" } as never });
    render(<MemoryRouter><StoreContext.Provider value={{ store, backend }}><Feedback ident="marlow/low-tide-traffic" /></StoreContext.Provider></MemoryRouter>);
    expect(await screen.findByText("The creator closed comments under this mod.")).toBeInTheDocument();
    expect(screen.getByText("Nice")).toBeInTheDocument();
    expect(screen.queryByLabelText("Write a comment")).toBeNull();
    expect(screen.queryByRole("button", { name: "Reply" })).toBeNull();
  });
});
