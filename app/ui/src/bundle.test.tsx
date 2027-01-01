import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";
import { bundleCode } from "./lib/share";

function setup(path = "/", signedIn = false) {
  const backend = new MockBackend({ simulate: false });
  const user = userEvent.setup();
  const ready = signedIn ? backend.account.signIn() : Promise.resolve();
  return ready.then(() => { render(<MemoryRouter initialEntries={[path]}><App backend={backend} /></MemoryRouter>); return { backend, user }; });
}
const link = (backend: MockBackend, p: unknown) => act(() => (backend as unknown as { emit(e: string, p: unknown): void }).emit("deeplink", p));

describe("a bundle code", () => {
  it("is read however it was typed, and nothing else is taken for one", () => {
    expect(bundleCode(" dusk23 ")).toBe("DUSK23");
    expect(bundleCode("horizon://bundle/DUSK23")).toBe("DUSK23");
    for (const no of ["", "dusk2", "dusk234", "dusk20", "DUSKI3", "a/b2cd"]) expect(bundleCode(no), no).toBeUndefined();
  });
});

describe("a shared bundle", () => {
  it("opens from its link, says who made it, and installs only what the person asks for", async () => {
    const { backend, user } = await setup();
    await screen.findByRole("heading", { name: /^Ready(, with warnings| to drive)$/ });
    const install = vi.spyOn(backend.catalog, "install");
    link(backend, { kind: "bundle", code: "DUSK23" });
    expect(await screen.findByRole("heading", { name: "Night Drive" })).toBeInTheDocument();
    expect(screen.getByText("What we use for late drives.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "sable" })).toBeInTheDocument();
    const list = await screen.findByRole("list", { name: "Mods in this bundle" });
    expect(within(list).getAllByRole("article")).toHaveLength(3);
    expect(install).not.toHaveBeenCalled();
    expect(screen.queryByRole("button", { name: "Report" })).toBeNull(); // needs an account
    const all = screen.getByRole("button", { name: "Get 1 mod" });
    await user.click(all);
    await waitFor(() => expect(install.mock.calls).toEqual([["delta/wave-riders"]])); // the two already here are left alone
    expect(await screen.findByText("Added 1 mod to Transfers")).toBeInTheDocument();
    expect(await screen.findByRole("button", { name: "In Transfers" })).toBeDisabled();
  });

  it("does not stay on Adding when the list cannot be read again afterwards", async () => {
    const { backend, user } = await setup("/bundle/DUSK23");
    const all = await screen.findByRole("button", { name: "Get 1 mod" });
    vi.spyOn(backend.settings, "get").mockRejectedValueOnce(new Error("The settings file is in use."));
    await user.click(all);
    expect(await screen.findByText("The settings file is in use.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Adding" })).toBeNull();
  });

  it("opens from a code typed into the search of Discover", async () => {
    const { user } = await setup("/discover");
    await user.type(await screen.findByRole("searchbox", { name: "Search mods" }), "dusk23");
    await user.click(await screen.findByRole("button", { name: "Open the bundle" }));
    expect(await screen.findByRole("heading", { name: "Night Drive" })).toBeInTheDocument();
  });

  it("says so when there is none with that code", async () => {
    await setup("/bundle/AAAAAA");
    expect(await screen.findByRole("heading", { name: "Can't open this bundle" })).toBeInTheDocument();
    expect(screen.getByText("No such bundle.")).toBeInTheDocument();
  });

  it("can be reported by a signed-in person", async () => {
    const { backend, user } = await setup("/bundle/DUSK23", true);
    const report = vi.spyOn(backend.catalog, "report");
    await user.click(await screen.findByRole("button", { name: "Report" }));
    const form = await screen.findByRole("dialog", { name: "Report Night Drive" });
    await user.type(within(form).getByLabelText("Details (optional)"), "Rude title");
    await user.click(within(form).getByRole("button", { name: "Send report" }));
    await waitFor(() => expect(report).toHaveBeenCalledWith("bundle", "DUSK23", "spam", "Rude title"));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Report Night Drive" })).toBeNull());
  });
});

describe("following a mod", () => {
  it("is a button on its page, and the mod is then in the Following tab", async () => {
    const { backend, user } = await setup("/discover?mod=delta/wave-riders", true);
    const page = await screen.findByRole("dialog", { name: "Mod details" });
    const button = await within(page).findByRole("button", { name: "Follow" });
    await waitFor(() => expect(button).toBeEnabled());
    await user.click(button);
    expect(await within(page).findByRole("button", { name: "Following" })).toHaveAttribute("aria-pressed", "true");
    expect((await backend.catalog.following()).mods).toEqual(["delta/wave-riders"]);
    await user.keyboard("{Escape}");
    await user.click(screen.getByRole("link", { name: /marlow/ }));
    await user.click(await screen.findByRole("tab", { name: /^Following/ }));
    const line = (await screen.findByRole("button", { name: "delta/wave-riders" })).closest("li")!;
    await user.click(within(line).getByRole("button", { name: "Unfollow" }));
    await waitFor(() => expect(screen.queryByRole("button", { name: "delta/wave-riders" })).toBeNull());
  });

  it("is not offered to a guest", async () => {
    await setup("/discover?mod=delta/wave-riders");
    const page = await screen.findByRole("dialog", { name: "Mod details" });
    await within(page).findByRole("button", { name: "Copy link" });
    expect(within(page).queryByRole("button", { name: "Follow" })).toBeNull();
  });
});

describe("deleting the account", () => {
  it("says what stays, wants the name typed, and signs out", async () => {
    const { backend, user } = await setup("/sign-in", true);
    const del = vi.spyOn(backend.account, "deleteAccount");
    await user.click(await screen.findByRole("tab", { name: /^Security/ }));
    await user.click(await screen.findByRole("button", { name: "Delete account…" }));
    const form = screen.getByRole("form", { name: "Delete your account" });
    expect(form).toHaveTextContent("the ones players can get now stay up under your name");
    const go = within(form).getByRole("button", { name: "Delete my account" });
    expect(go).toBeDisabled();
    await user.type(within(form).getByRole("textbox"), "somebody");
    expect(go).toBeDisabled();
    await user.clear(within(form).getByRole("textbox"));
    await user.type(within(form).getByRole("textbox"), "Marlow");
    await user.click(go);
    expect(del).toHaveBeenCalledWith("Marlow");
    expect(await screen.findByText("Your account was deleted")).toBeInTheDocument();
    expect(await screen.findByRole("button", { name: "Sign in with Fluxer" })).toBeInTheDocument();
  });
});
