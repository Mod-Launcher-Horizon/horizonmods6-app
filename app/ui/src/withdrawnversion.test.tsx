import { render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { expect, it, vi } from "vitest";
import { App } from "./App";
import type { WorkshopVersion } from "./ipc/contract";
import { MockBackend } from "./ipc/mock";

it("shows who ended a version in the server's words, and does not call a hidden mod live", async () => {
  const backend = new MockBackend({ simulate: false });
  await backend.account.signIn();
  const v = (rev: string, more: Partial<WorkshopVersion>): WorkshopVersion => ({ rev, channel: "release", status: "published", note: null, at: "2026-12-01T00:00:00Z", size: 10, downloads: 0, checks: "none", revoked: false, ...more }) as WorkshopVersion;
  const words = "Revoked by moderators (malware). Contact support before publishing again.";
  const p = (await backend.workshop.projects())[0]!;
  vi.spyOn(backend.workshop, "projects").mockResolvedValue([{ ...p, hidden: true, versions: [v("1.2.0", {}), v("1.1.0", { status: "withdrawn", revoked: true, note: words }), v("1.0.0", { status: "withdrawn", note: "Breaks the HUD." })] }]);
  render(<MemoryRouter initialEntries={["/workshop"]}><App backend={backend} /></MemoryRouter>);
  expect(await screen.findByText(words)).toBeInTheDocument();
  expect(screen.getByText(/switched off on every PC/)).toBeInTheDocument();
  expect(screen.getAllByText(/Withdrawn/)).toHaveLength(2);
  expect(screen.getByText("Not in Discover while the mod is hidden.")).toBeInTheDocument();
  expect(screen.queryByText(/Live in Discover/)).toBeNull();
  expect(screen.queryByText(/not accepted/)).toBeNull();
});
