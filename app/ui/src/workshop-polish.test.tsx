import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { MemoryRouter } from "react-router";
import { App } from "./App";
import { ChangelogEdit } from "./components/ChangelogEdit";
import { PublishLine, draftAt, stuckAt } from "./components/PublishLine";
import type { WorkshopVersion } from "./ipc/contract";
import { MockBackend } from "./ipc/mock";
import { createAppStore, StoreContext } from "./state/store";

const version = (over: Partial<WorkshopVersion>): WorkshopVersion => ({ rev: "1.0.0", channel: "release", status: "in_review", note: null, at: "2026-12-01T00:00:00Z", size: 1, downloads: 0, ...over });

describe("the publish line", () => {
  it("says where a version is stuck, only from what the server says", () => {
    expect(stuckAt(version({ checks: "running" }))).toMatchObject({ at: "Checks", tone: "warn" });
    expect(stuckAt(version({ checks: "failed" }))).toMatchObject({ at: "Checks", tone: "bad" });
    expect(stuckAt(version({ checks: "passed" }))).toMatchObject({ at: "Moderator" });
    expect(stuckAt(version({ status: "changes_requested" }))!.next).toMatch(/publish a new version/);
    expect(stuckAt(version({ status: "published" }))).toMatchObject({ at: null });
    expect(stuckAt(version({ status: "withdrawn" }))).toBeNull();
    expect(stuckAt(version({ status: "published", revoked: true }))).toBeNull();
    expect(draftAt({ folder: false, built: false, verified: true }).at).toBe("Folder");
    expect(draftAt({ folder: true, built: true, verified: false }).next).toMatch(/^Verify your repository/);
  });

  it("leaves the checks out where none ran, and marks the current station", () => {
    render(<PublishLine label="Where it is" stuck={stuckAt(version({ checks: "none" }))!} />);
    const steps = within(screen.getByRole("list", { name: "Where it is" })).getAllByRole("listitem");
    expect(steps).toHaveLength(4);
    expect(steps.find((s) => s.getAttribute("aria-current") === "step")).toHaveTextContent("Moderator");
    expect(screen.getByText("Waiting for a moderator.")).toBeInTheDocument();
  });
});

describe("a published changelog", () => {
  const show = (backend: MockBackend, v: WorkshopVersion) => render(<StoreContext.Provider value={{ store: createAppStore(backend), backend }}><ChangelogEdit ident="marlow/low-tide-traffic" version={v} /></StoreContext.Provider>);

  it("is sent for review, and the old text stays", async () => {
    const backend = new MockBackend({ simulate: false });
    const send = vi.spyOn(backend.workshop, "setChangelog");
    show(backend, version({ rev: "1.4.2", status: "published", changelog: "Old." }));
    await userEvent.click(screen.getByRole("button", { name: "Edit changelog of 1.4.2" }));
    expect(screen.getByRole("button", { name: "Save changelog" })).toBeDisabled();
    await userEvent.clear(screen.getByLabelText("Changelog of 1.4.2"));
    await userEvent.type(screen.getByLabelText("Changelog of 1.4.2"), "New.");
    await userEvent.click(screen.getByRole("button", { name: "Send for review" }));
    expect(send).toHaveBeenCalledWith("marlow/low-tide-traffic", "1.4.2", "New.");
    expect((await backend.workshop.projects())[0]!.versions.find((v) => v.rev === "1.4.2")).toMatchObject({ changelog: expect.stringContaining("Fewer cars"), pendingChangelog: "New." });
  });

  it("shows what waits, and why one was turned down", async () => {
    const backend = new MockBackend({ simulate: false });
    const send = vi.spyOn(backend.workshop, "setChangelog").mockResolvedValue();
    const { rerender } = show(backend, version({ status: "published", changelog: "Old.", pendingChangelog: "Waiting text." }));
    expect(screen.getByRole("status")).toHaveTextContent("Players still read the old one.");
    await userEvent.click(screen.getByRole("button", { name: "Withdraw change" }));
    expect(send).toHaveBeenCalledWith("marlow/low-tide-traffic", "1.0.0", "Old.");
    rerender(<StoreContext.Provider value={{ store: createAppStore(backend), backend }}><ChangelogEdit ident="marlow/low-tide-traffic" version={version({ status: "published", changelog: "Old.", changelogRejected: "No adverts." })} /></StoreContext.Provider>);
    expect(screen.getByRole("status")).toHaveTextContent("No adverts.");
  });
});

describe("badges in the Workshop", () => {
  it("count new comments and open bugs, and new ones are cleared once read", async () => {
    localStorage.setItem("hz.tour.workshop", "1");
    const backend = new MockBackend({ simulate: false, role: "creator" });
    const seen = vi.spyOn(backend.workshop, "commentsSeen");
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/workshop"]}><App backend={backend} /></MemoryRouter>);
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    const projects = await screen.findByRole("complementary", { name: "Projects" });
    expect(within(projects).getByText("3 new comments")).toBeInTheDocument();
    expect(within(projects).getByText("1 open bug report")).toBeInTheDocument();
    expect(screen.getByRole("list", { name: "Where 1.5.0-beta.1 is" })).toBeInTheDocument();
    await user.click(screen.getByRole("tab", { name: /^Comments/ }));
    await waitFor(() => expect(seen).toHaveBeenCalledWith("marlow/low-tide-traffic"));
    await waitFor(() => expect(within(projects).queryByText("3 new comments")).not.toBeInTheDocument());
    expect(within(projects).getByText("1 open bug report")).toBeInTheDocument();
  });
});
