import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { describe, expect, it, vi } from "vitest";
import { NotesBell } from "./components/NotesBell";
import { MockBackend } from "./ipc/mock";
import type { CreatorStatus } from "./ipc/contract";
import { SignInPanel } from "./screens/SignIn";
import { Workshop } from "./screens/Workshop";
import { StoreContext, createAppStore } from "./state/store";

async function show(screenOf: React.ReactNode, role: CreatorStatus["role"] = "creator", prepare?: (b: MockBackend) => void) {
  localStorage.setItem("hz-workshop-tour", "1");
  const backend = new MockBackend({ onboarded: true, simulate: false, role });
  await backend.account.signIn();
  prepare?.(backend);
  const store = createAppStore(backend);
  await store.getState().refresh();
  render(<StoreContext.Provider value={{ store, backend }}><MemoryRouter>{screenOf}</MemoryRouter></StoreContext.Provider>);
  return { user: userEvent.setup(), backend, store };
}

describe("messages from the team", () => {
  it("shows them in the bell beside releases and marks one read on a click", async () => {
    const { user, backend } = await show(<NotesBell />, "creator", (b) => {
      b.teamNotices = [{ id: "t1", kind: "report_closed", title: "Your report has been handled", body: "Thank you for telling us.", createdAt: new Date().toISOString(), read: false }];
    });
    await user.click(screen.getByRole("button", { name: /^Notifications/ }));
    const line = await screen.findByRole("button", { name: /Your report has been handled/ });
    expect(line).toHaveTextContent("Thank you for telling us.");
    expect(screen.getAllByRole("listitem")[0]).toContainElement(line); // the newest comes first
    expect(screen.getByRole("button", { name: "Notifications, 2 unread" })).toBeInTheDocument();
    await user.click(line);
    expect(screen.getByRole("button", { name: "Notifications, 1 unread" })).toBeInTheDocument();
    expect(backend.teamNotices[0]?.read).toBe(true);
  });
});

describe("another account", () => {
  it("has its own choice about 18+ mods on screen at once", async () => {
    const { backend, store } = await show(null);
    const mine = await backend.settings.get();
    store.setState({ settings: { ...mine, nsfw: true } });
    vi.spyOn(backend.settings, "get").mockResolvedValue({ ...mine, nsfw: false });
    backend.emit("account", { kind: "member", handle: "bob", offlineUntil: null });
    await waitFor(() => expect(store.getState().settings?.nsfw).toBe(false));
  });
});

describe("a locked profile", () => {
  it("says so with the reason and offers nothing to change", async () => {
    await show(<SignInPanel />, "creator", (b) => {
      vi.spyOn(b.account, "look").mockResolvedValue({ avatar: null, banner: null, theme: "", avatarMode: "auto", bannerMode: "theme", locked: { reason: "advertising" } });
    });
    expect(await screen.findByText("A moderator locked your picture, banner and bio")).toBeInTheDocument();
    expect(screen.getByText("Reason: advertising")).toBeInTheDocument();
    for (const name of ["Change picture", "Change banner", "Add", "Edit"]) expect(screen.queryByRole("button", { name })).toBeNull();
  });

  it("shows a lock set while the bio was being written, and keeps no success", async () => {
    const { user, backend, store } = await show(<SignInPanel />);
    await user.click(await screen.findByRole("button", { name: "Add" }));
    await user.type(screen.getByLabelText("Your line"), "Hello");
    vi.spyOn(backend.account, "setBio").mockRejectedValue(new Error("A moderator locked your picture, banner and bio: advertising."));
    vi.spyOn(backend.account, "look").mockResolvedValue({ avatar: null, banner: null, theme: "", avatarMode: "auto", bannerMode: "theme", locked: { reason: "advertising" } });
    await user.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByText("Reason: advertising")).toBeInTheDocument();
    expect(store.getState().toasts.map((t) => t.text)).toEqual(["A moderator locked your picture, banner and bio: advertising."]);
    expect(screen.queryByLabelText("Your line")).toBeNull();
  });
});

describe("deleting a mod players could get", () => {
  it("asks a moderator, says it waits, and can be taken back", async () => {
    const { user, backend } = await show(<Workshop />, "creator", (b) => { b.markReleased(); });
    await user.click(await screen.findByRole("button", { name: "Ask to delete" }));
    const ask = await screen.findByRole("dialog", { name: /^Ask to delete / });
    const sent = vi.spyOn(backend.workshop, "deleteProject");
    await user.type(within(ask).getByRole("textbox"), "I am leaving");
    await user.click(within(ask).getByRole("button", { name: "Send request" }));
    expect(await screen.findByText("Waiting for a moderator to delete this mod")).toBeInTheDocument();
    expect(sent).toHaveBeenCalledWith("marlow/low-tide-traffic", "I am leaving");
    expect(screen.queryByRole("button", { name: "Ask to delete" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Keep the mod" }));
    expect(await screen.findByRole("button", { name: "Ask to delete" })).toBeInTheDocument();
    expect(await backend.workshop.projects()).toHaveLength(1);
  });

  it("shows why the last request was turned down and lets them ask again", async () => {
    await show(<Workshop />, "creator", (b) => { b.markReleased({ status: "rejected", at: "2026-12-21T00:00:00Z", message: "Three other mods need this one." }); });
    expect(await screen.findByText("Your request to delete this mod was turned down")).toBeInTheDocument();
    expect(screen.getByText("Three other mods need this one.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Ask to delete" })).toBeInTheDocument();
  });
});

describe("someone whose creator role was taken away", () => {
  it("can withdraw and delete their mods, and nothing else", async () => {
    await show(<Workshop />, "user", (b) => { b.markReleased(); });
    expect(await screen.findByText(/You can still withdraw and delete the mods you published/)).toBeInTheDocument();
    expect(await screen.findByRole("button", { name: "Ask to delete" })).toBeInTheDocument();
    expect(screen.getAllByRole("button", { name: /^Withdraw / }).length).toBeGreaterThan(0);
    for (const name of ["+ New", "Mark as 18+", "Hide", "Choose folder"]) expect(screen.queryByRole("button", { name })).toBeNull();
  });

  it("shows a plain player only the application", async () => {
    const { backend } = await show(<Workshop />, "user", (b) => { vi.spyOn(b.workshop, "projects").mockResolvedValue([]); });
    await waitFor(() => expect(backend.workshop.projects).toHaveBeenCalled());
    expect(screen.queryByText(/withdraw and delete the mods/)).toBeNull();
    expect(screen.queryByRole("button", { name: "Ask to delete" })).toBeNull();
  });
});
