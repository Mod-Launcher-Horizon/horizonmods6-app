import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { expect, it, vi } from "vitest";
import { App } from "./App";
import type { Transfer } from "./ipc/contract";
import { MockBackend } from "./ipc/mock";

const open = (path: string, backend: MockBackend) => { render(<MemoryRouter initialEntries={[path]}><App backend={backend} /></MemoryRouter>); return backend; };

it("a download says only what is known about it", async () => {
  const backend = open("/transfers", new MockBackend({ simulate: false }));
  await screen.findByRole("heading", { name: "Transfers", level: 1 });
  const t = (ident: string, bytesDone: number, bytesTotal: number, bytesPerSec: number): Transfer => ({ id: ident, ident, rev: "1.0.0", state: "active", bytesDone, bytesTotal, bytesPerSec, error: null });
  act(() => (backend as unknown as { emit(e: string, p: unknown): void }).emit("transfers", [
    t("a/starting", 0, 48e6, 0), t("a/slow", 1e6, 3e9, 40_000), t("a/no-size", 5e6, 0, 400_000), t("a/normal", 1e6, 48e6, 1e6)]));
  const said = (await screen.findAllByRole("progressbar")).map((bar) => bar.nextElementSibling!.textContent!.trim());
  expect(said).toEqual(["0 kB of 48.0 MB", "40 kB/s · 21 h left · 1.0 MB of 3.0 GB", "400 kB/s · 5.0 MB", "1.0 MB/s · 47 s left · 1.0 MB of 48.0 MB"]);
});

it("a mod's page says 1 install", async () => {
  const backend = new MockBackend({ simulate: false });
  const detail = backend.catalog.detail;
  vi.spyOn(backend.catalog, "detail").mockImplementation(async (i) => ({ ...(await detail(i)), installs: 1 }));
  open("/discover?mod=marlow/low-tide-traffic", backend);
  const dialog = await screen.findByRole("dialog");
  await vi.waitFor(() => expect(dialog).toHaveTextContent(/· 1 install(?!s)/));
});

it("the first steps say 1 file", async () => {
  const backend = new MockBackend({ simulate: false, onboarded: false });
  const saves = await backend.saves.get();
  vi.spyOn(backend.saves, "get").mockResolvedValue({ ...saves, dir: "C:/saves", snapshots: [{ ...saves.snapshots[0]!, files: 1 }] });
  open("/onboarding", backend);
  for (let n = 0; n < 6 && !screen.queryByText(/Latest copy/); n++) await userEvent.click(await screen.findByRole("button", { name: "Next" }));
  expect(screen.getByText(/Latest copy/)).toHaveTextContent("Latest copy: 1 file, ");
});
