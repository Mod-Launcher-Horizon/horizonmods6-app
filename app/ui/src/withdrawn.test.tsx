import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

describe("a withdrawn version (issue 64)", () => {
  it("is explained in the mod panel, with the version offered now to install", async () => {
    const backend = new MockBackend({ simulate: false });
    const list = await backend.library.list();
    const [first, second] = [list[0]!, list[1]!];
    vi.spyOn(backend.library, "list").mockResolvedValue(list.map((m, i) => (
      i === 0 ? { ...m, rev: "1.4.0", withdrawn: true, offeredRev: "1.2.0" } : i === 1 ? { ...m, withdrawn: true, offeredRev: null } : m
    )));
    const install = vi.spyOn(backend.catalog, "install");
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/garage"]}><App backend={backend} /></MemoryRouter>);
    await user.click((await screen.findAllByText(first.title))[0]!);
    expect(await screen.findByText("Withdrawn by its creator")).toBeInTheDocument();
    expect(screen.getByText(/Version 1\.4\.0 is no longer offered/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Install 1.2.0" }));
    expect(install).toHaveBeenCalledWith(first.ident, "1.2.0");
    await user.click((await screen.findAllByText(second.title))[0]!);
    expect(await screen.findByText(/No other version is offered/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Install \d/ })).toBeNull();
  });
});
