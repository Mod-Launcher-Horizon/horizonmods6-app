import { fireEvent, act, cleanup, render, screen, within, waitFor } from "@testing-library/react";
import { useEffect } from "react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter, useLocation } from "react-router";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend, type MockOptions } from "./ipc/mock";
import { createAppStore } from "./state/store";

function setup(path = "/", opts: MockOptions = {}) {
  const backend = new MockBackend(opts);
  const user = userEvent.setup();
  render(<MemoryRouter initialEntries={[path]}><App backend={backend} /></MemoryRouter>);
  return { backend, user };
}

function LocationSpy({ onChange }: { onChange: (p: string) => void }) {
  const l = useLocation();
  useEffect(() => onChange(l.pathname + l.search), [l, onChange]);
  return null;
}

describe("Game ports in Settings", () => {
  it("switches between installed ports, and asks about the shaders only when taking one off", async () => {
    const { user, backend } = setup("/settings", { onboarded: true });
    expect(await screen.findByRole("button", { name: "Use larp" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Use larp" }));
    await waitFor(async () => expect((await backend.launcher.get()).exe).toMatch(/powershell/i));
    expect(await screen.findByRole("button", { name: "Use Sample port" })).toBeInTheDocument();

    // a port with its own shader cache gets the question; one that keeps its own does not
    await user.click(screen.getByRole("button", { name: "Uninstall larp" }));
    const dialog = within(await screen.findByRole("dialog", { name: "Uninstall larp?" }));
    expect(dialog.getByText(/Your saves are kept/)).toBeInTheDocument();
    expect(dialog.getByRole("checkbox", { name: /Also delete its shaders/ })).not.toBeChecked();
    await user.click(dialog.getByRole("button", { name: "Uninstall" }));
    await waitFor(async () => expect((await backend.ports.installed()).map((p) => p.id)).toEqual(["sample-port"]));

    await user.click(await screen.findByRole("button", { name: "Uninstall Sample port" }));
    const last = within(await screen.findByRole("dialog", { name: "Uninstall Sample port?" }));
    expect(last.queryByRole("checkbox")).toBeNull();
    expect(last.getByText(/your only port/)).toBeInTheDocument();
    await user.click(last.getByRole("button", { name: "Uninstall" }));
    expect(await screen.findByText(/No port is installed/)).toBeInTheDocument();
  });
});

describe("Save snapshots in Settings", () => {
  it("is off until a folder is chosen, then lists copies and asks before putting one back", async () => {
    const { user, backend } = setup("/settings", { onboarded: true });
    expect(await screen.findByText("Save snapshots")).toBeInTheDocument();
    expect(screen.getByText("No folder chosen")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Copy now" })).toBeNull();

    await user.click(screen.getByRole("button", { name: "Choose save folder" }));
    expect(await screen.findByText(/tide-lines/)).toBeInTheDocument();
    // the folder is copied the moment it is chosen
    const list = await screen.findByRole("list", { name: "Copies of your saves" });
    expect(within(list).getAllByRole("listitem")).toHaveLength(1);

    await user.click(within(list).getByRole("button", { name: /Put back the copy/ }));
    expect(screen.getByText("Replace your saves with this copy?")).toBeInTheDocument();
    expect((await backend.saves.get()).snapshots).toHaveLength(1);
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect((await backend.saves.get()).snapshots).toHaveLength(1);
    await user.click(within(list).getByRole("button", { name: /Put back the copy/ }));
    await user.click(screen.getByRole("button", { name: "Yes, put it back" }));
    await waitFor(async () => expect((await backend.saves.get()).snapshots).toHaveLength(2));

    await user.click(screen.getByRole("button", { name: "Turn off" }));
    expect(await screen.findByText("No folder chosen")).toBeInTheDocument();
  });
});

describe("Another creator's profile", () => {
  it("opens inside the app from a mod's byline, with Follow and their mods", async () => {
    const { user } = setup("/creator/marlow");
    expect(await screen.findByRole("heading", { name: /marlow/ })).toBeInTheDocument();
    expect(await screen.findByRole("button", { name: "Sign in to follow" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: /^Mods/ })).toBeInTheDocument();
    await user.click(screen.getByRole("tab", { name: "About" }));
    expect(screen.getByText("Role")).toBeInTheDocument();
  });

  it("says so when there is no such person", async () => {
    setup("/creator/nobody");
    expect(await screen.findByText("No such person")).toBeInTheDocument();
  });
});

describe("Profile", () => {
  it("replaces the signed-in card with the website profile: role, tabs, and Following with Unfollow", async () => {
    const { user } = setup("/");
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    expect(await screen.findByRole("tab", { name: /^Mods/ })).toBeInTheDocument();
    expect(screen.queryByText(/^Signed in as/)).toBeNull();
    expect(screen.getAllByRole("button", { name: "Sign out" }).length).toBeGreaterThan(0);
    expect(screen.getByRole("button", { name: "Reset to stock" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: /^(Add|Edit)$/ }));
    await user.type(screen.getByLabelText("Your line"), "Neon and rain");
    await user.click(within(screen.getByLabelText("Your line").closest("form")!).getByRole("button", { name: "Save" }));
    expect(await screen.findByText("Neon and rain")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Change banner" }));
    await user.click(screen.getByRole("menuitem", { name: "Change banner" }));
    await user.click(await screen.findByRole("radio", { name: "Theme 3" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Choose image" })).toBeNull());
    await user.click(screen.getByRole("button", { name: "Change picture" }));
    await user.click(screen.getByRole("menuitem", { name: "Change picture" }));
    await screen.findByRole("button", { name: /Letter/ });
    expect(screen.queryByRole("button", { name: /Upload image/ })).toBeNull(); // own pictures are off for now
    await user.click(screen.getByRole("button", { name: /Letter/ }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Choose image" })).toBeNull());
    await user.click(screen.getByRole("tab", { name: /^Following/ }));
    expect(await screen.findByRole("button", { name: "@sable" })).toBeInTheDocument();
    await user.click(screen.getAllByRole("button", { name: "Unfollow" })[0]!);
    await waitFor(() => expect(screen.queryByRole("button", { name: "@sable" })).toBeNull());
  });
});

describe("Security in the profile", () => {
  async function openSecurity(level: "standard" | "maximum") {
    const { user, backend } = setup("/");
    backend.secLevel = level;
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("tab", { name: /^Security/ }));
    return { user, backend };
  }

  it("shows the level, what the website holds, and ends another sign-in but not this computer's", async () => {
    const { user } = await openSecurity("standard");
    expect(await screen.findByRole("heading", { name: /Standard/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Set up Maximum on the website" })).toBeInTheDocument();
    expect(screen.getByText("This computer")).toBeInTheDocument();
    expect(screen.getAllByRole("button", { name: "End" })).toHaveLength(1);
    await user.click(screen.getByRole("button", { name: "End" }));
    await waitFor(() => expect(screen.queryByRole("button", { name: "End" })).toBeNull());
  });

  it("on Maximum, asks for the passkey in the browser before signing out everywhere, then goes through", async () => {
    const { user, backend } = await openSecurity("maximum");
    expect(await screen.findByRole("heading", { name: /Maximum/ })).toBeInTheDocument();
    expect(screen.getByRole("list", { name: "Summary" })).toHaveTextContent(/2 passkeys: Laptop, Phone/);
    const open = vi.spyOn(backend.system, "openUrl");
    await user.click(screen.getAllByRole("button", { name: "Sign out everywhere" })[0]!);
    const banner = await screen.findByRole("alert");
    expect(within(banner).getByText("This needs your passkey")).toBeInTheDocument();
    expect(within(banner).getByRole("button", { name: "I confirmed, continue" })).toBeDisabled();
    await user.click(within(banner).getByRole("button", { name: "Confirm in the browser" }));
    await waitFor(() => expect(open).toHaveBeenCalledWith(expect.stringMatching(/\/stepup\?code=mock-confirm-code$/)));
    // the number the website shows too, so the person can tell the page is confirming this request
    expect(within(banner).getByText(/Check that the website shows this number/)).toHaveTextContent("12 34");
    await user.click(within(banner).getByRole("button", { name: "I confirmed, continue" }));
    await waitFor(async () => expect((await backend.account.get()).kind).toBe("guest"));
  });
});

describe("A link that started the app", () => {
  it("opens the mod it names instead of staying on Home", async () => {
    const backend = new MockBackend({ simulate: false });
    vi.spyOn(backend.system, "pendingLink").mockResolvedValueOnce({ kind: "mod", ident: "kestrel/pulse-hook-kit" });
    const nav = vi.fn();
    render(<MemoryRouter initialEntries={["/"]}><LocationSpy onChange={nav} /><App backend={backend} /></MemoryRouter>);
    await waitFor(() => expect(nav).toHaveBeenCalledWith("/discover?mod=kestrel/pulse-hook-kit"));
  });
});

describe("Notification bell", () => {
  it("is not shown to guests; for a member it lists releases, opens the mod and marks it read", async () => {
    const { user } = setup("/");
    await screen.findByRole("link", { name: "Guest, sign in" });
    expect(screen.queryByRole("button", { name: /Notifications/ })).toBeNull();
    await user.click(screen.getByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    const bell = await screen.findByRole("button", { name: "Notifications, 1 unread" }, { timeout: 10000 });
    await user.click(screen.getByRole("link", { name: "Home" }));
    expect(await screen.findByRole("region", { name: "New from creators you follow" })).toHaveTextContent("Pulse Hook Kit");
    await user.click(bell);
    expect(await screen.findByText("Night Traffic")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: /Pulse Hook Kit/ }));
    expect(await screen.findByRole("button", { name: "Notifications" })).toBeInTheDocument();
  }, 20000);
});

describe("Repair", () => {
  it("shows Repair only for a mod whose files are damaged and asks the backend to download it again", async () => {
    const backend = new MockBackend({ simulate: false });
    const list = await backend.library.list(); const first = list[0]!;
    vi.spyOn(backend.library, "list").mockResolvedValue(list.map((m, i) => (i === 0 ? { ...m, damaged: true } : m)));
    const repair = vi.spyOn(backend.library, "repair");
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/garage"]}><App backend={backend} /></MemoryRouter>);
    await user.click((await screen.findAllByText(first.title))[0]!);
    await user.click(await screen.findByRole("button", { name: "Repair" }));
    expect(repair).toHaveBeenCalledWith(first.ident);
  });
});

describe("Reviewed releases", () => {
  it("marks a revoked mod and warns about unreviewed code in its panel", async () => {
    const backend = new MockBackend({ simulate: false });
    const list = await backend.library.list();
    const [first, second] = [list[0]!, list[1]!];
    vi.spyOn(backend.library, "list").mockResolvedValue(list.map((m, i) => (i === 0 ? { ...m, revoked: "malware", review: "reviewed" as const } : i === 1 ? { ...m, review: "unknown" as const, nativeCode: true } : m)));
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/garage"]}><App backend={backend} /></MemoryRouter>);
    await user.click((await screen.findAllByText(first.title))[0]!);
    expect(await screen.findByText("Revoked by HorizonMods moderators")).toBeInTheDocument();
    await user.click((await screen.findAllByText(second.title))[0]!);
    expect(await screen.findByText("Unreviewed code")).toBeInTheDocument();
  });

  it("says when installs and updates are paused because the index expired, and tries again", async () => {
    const backend = new MockBackend({ simulate: false });
    backend.indexState = "expired";
    const refresh = vi.spyOn(backend.updates, "refreshIndex");
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/"]}><App backend={backend} /></MemoryRouter>);
    expect(await screen.findByText(/new installs and updates are paused/, {}, { timeout: 8000 })).toBeInTheDocument();
    backend.indexState = "fresh";
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(refresh).toHaveBeenCalled();
    await waitFor(() => expect(screen.queryByText(/new installs and updates are paused/)).toBeNull());
  }, 15000);
});

describe("Repair after changed code", () => {
  it("offers Repair, with the reason, once a launch was refused because a reviewed mod's code changed", async () => {
    const backend = new MockBackend({ simulate: false });
    const list = await backend.library.list(); const first = list[0]!;
    vi.spyOn(backend.library, "list").mockResolvedValue(list.map((m, i) => (i === 0 ? { ...m, codeChanged: true } : m)));
    const repair = vi.spyOn(backend.library, "repair");
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/garage"]}><App backend={backend} /></MemoryRouter>);
    await user.click((await screen.findAllByText(first.title))[0]!);
    expect(await screen.findByText("Files changed on this PC")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Repair" }));
    expect(repair).toHaveBeenCalledWith(first.ident);
  });
});

describe("App update bar", () => {
  it("offers a newer app a few seconds after start, installs on request and goes away on Later", async () => {
    const backend = new MockBackend({ simulate: false });
    const apply = vi.spyOn(backend.updates, "applyApp").mockResolvedValue(undefined);
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/"]}><App backend={backend} /></MemoryRouter>);
    const bar = await screen.findByText(/HorizonMods 0\.2\.0 is ready/, {}, { timeout: 10000 });
    expect(bar).toHaveTextContent("You have 0.1.0");
    await user.click(screen.getByRole("button", { name: "Install and restart" }));
    expect(apply).toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Later" }));
    expect(screen.queryByText(/is ready/)).toBeNull();
  }, 20000);
});

describe("Home", () => {
  it("points to the ports when the game is the Xbox Series build and no launcher is set", async () => {
    const backend = new MockBackend();
    const status = await backend.game.status();
    vi.spyOn(backend.game, "status").mockResolvedValue({ ...status, installs: status.installs.map((i) => ({ ...i, consoleBuild: true })) });
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/"]}><App backend={backend} /></MemoryRouter>);
    const note = await screen.findByRole("region", { name: "Port needed" });
    expect(note).toHaveTextContent(/Xbox Series build/);
    await user.click(within(note).getByRole("button", { name: "Install a game port" }));
    expect(await screen.findByRole("dialog", { name: "Game ports" })).toBeInTheDocument();
  });

  it("offers a port the person already has, once, and sets it as the launcher", async () => {
    const backend = new MockBackend();
    const status = await backend.game.status();
    vi.spyOn(backend.game, "status").mockResolvedValue({ ...status, installs: status.installs.map((i) => ({ ...i, consoleBuild: true })) });
    const url = (await backend.ports.list()).items.find((p) => p.installable)!.url;
    backend.foundCopies[url] = "C:\\Users\\me\\AppData\\Local\\Programs\\Sample\\Sample.exe";
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/"]}><App backend={backend} /></MemoryRouter>);
    const offer = await screen.findByRole("region", { name: "Port found" });
    expect(offer).toHaveTextContent(/Sample\.exe/);
    await user.click(within(offer).getByRole("button", { name: /^Use / }));
    await waitFor(() => expect(screen.queryByRole("region", { name: "Port found" })).toBeNull());
    expect(screen.queryByRole("region", { name: "Port needed" })).toBeNull();
  });

  it("shows no install notice next to a port that was found", async () => {
    const backend = new MockBackend();
    const status = await backend.game.status();
    vi.spyOn(backend.game, "status").mockResolvedValue({ ...status, installs: status.installs.map((i) => ({ ...i, consoleBuild: true })) });
    backend.foundCopies[(await backend.ports.list()).items.find((p) => p.installable)!.url] = "D:\\\\Sample\\\\Sample.exe";
    render(<MemoryRouter initialEntries={["/"]}><App backend={backend} /></MemoryRouter>);
    await screen.findByRole("region", { name: "Port found" });
    expect(screen.queryByRole("button", { name: "Install a game port" })).toBeNull();
  });

  it("does not show the port notice while something that starts the game is switched on", async () => {
    const backend = new MockBackend();
    const status = await backend.game.status();
    vi.spyOn(backend.game, "status").mockResolvedValue({ ...status, installs: status.installs.map((i) => ({ ...i, consoleBuild: true })) });
    const list = await backend.library.list(); const first = list[0]!;
    vi.spyOn(backend.library, "list").mockResolvedValue(list.map((m, i) => (i === 0 ? { ...m, enabled: true, startsGame: true } : m)));
    render(<MemoryRouter initialEntries={["/"]}><App backend={backend} /></MemoryRouter>);
    await screen.findByRole("heading", { name: /^Ready(, with warnings| to drive)$/ });
    expect(screen.queryByRole("region", { name: "Port needed" })).toBeNull();
  });

  it("shows game status, the load horizon summary and a Launch button", async () => {
    setup();
    expect(await screen.findByRole("heading", { name: /^Ready(, with warnings| to drive)$/ })).toBeInTheDocument();
    expect(screen.getByRole("img", { name: /Loadout health: \d+ fine/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Launch with mods" })).toBeEnabled();
  });

  it("switches the launch mode and launches stock", async () => {
    const { user, backend } = setup();
    await screen.findByRole("heading", { name: /^Ready(, with warnings| to drive)$/ });
    await user.click(screen.getByRole("radio", { name: "Stock" }));
    await user.click(screen.getByRole("button", { name: "Launch stock" }));
    await waitFor(() => expect(screen.getByRole("heading", { name: "Game is running" })).toBeInTheDocument());
    expect((await backend.apply.launchState()).mode).toBe("stock");
  });

  it("toggles a mod and shows the clash note for the selected one", async () => {
    const { user } = setup();
    await screen.findByRole("heading", { name: /^Ready(, with warnings| to drive)$/ });
    await user.click(within(screen.getByRole("main")).getByRole("button", { name: /Low Tide Traffic/ }));
    expect(within(screen.getByRole("complementary", { name: "Selected mod" })).getByText(/both write/)).toBeInTheDocument();
    const sw = screen.getByRole("switch", { name: "Quiet Streets on" });
    await user.click(sw);
    await waitFor(() => expect(screen.getByRole("switch", { name: "Quiet Streets on" })).toBeChecked());
  });
});

describe("Sequence", () => {
  it("moves a row with the keyboard and explains clashes", async () => {
    const { user } = setup("/sequence");
    const list = await screen.findByRole("list", { name: "Load sequence" });
    const first = within(list).getAllByRole("listitem")[0] as HTMLElement;
    first.focus();
    await user.keyboard("{Alt>}{ArrowDown}{/Alt}");
    await waitFor(() => expect(within(screen.getByRole("list", { name: "Load sequence" })).getAllByRole("listitem")[1]).toHaveAccessibleName(/^2\. Gulf Coast Dusk/));
    expect(screen.getAllByText(/Low Tide Traffic and Salt & Chrome Pack both write/).length).toBeGreaterThan(0);
  });

  it("keeps a locked row in its place when its neighbour is moved", async () => {
    const { user } = setup("/sequence");
    const rows = () => within(screen.getByRole("list", { name: "Load sequence" })).getAllByRole("listitem");
    await screen.findByRole("list", { name: "Load sequence" });
    const lock = within(rows()[0]!).getByRole("button", { name: /^(Lock|Unlock) / });
    if (lock.getAttribute("aria-pressed") === "false") await user.click(lock);
    await waitFor(() => expect(rows()[0]!).toHaveAccessibleName(/locked/));
    const [first, second] = [rows()[0]!.getAttribute("aria-label"), rows()[1]!.getAttribute("aria-label")];
    expect(within(rows()[1]!).getByRole("button", { name: /up$/ })).toBeDisabled();
    rows()[1]!.focus();
    await user.keyboard("{Alt>}{ArrowUp}{/Alt}");
    expect([rows()[0]!.getAttribute("aria-label"), rows()[1]!.getAttribute("aria-label")]).toEqual([first, second]);
  });

  it("auto-sort puts dependencies first", async () => {
    const { user } = setup("/sequence");
    await screen.findByRole("list", { name: "Load sequence" });
    await user.click(screen.getByRole("button", { name: "Auto-sort" }));
    await waitFor(() => expect(within(screen.getByRole("list", { name: "Load sequence" })).getAllByRole("listitem")[0]).toHaveAccessibleName(/Pulse runtime|Gulf Coast Dusk/));
    const names = within(screen.getByRole("list", { name: "Load sequence" })).getAllByRole("listitem").map((li) => li.getAttribute("aria-label"));
    expect(names.findIndex((n) => n?.includes("Pulse runtime"))).toBeLessThan(names.findIndex((n) => n?.includes("Low Tide Traffic")));
  });
});

describe("Discover", () => {
  it("searches the catalog and queues a transfer", async () => {
    const { user, backend } = setup("/discover");
    await user.type(await screen.findByRole("searchbox", { name: "Search mods" }), "wave");
    const card = await screen.findByRole("article");
    expect(within(card).getByText("Wave Riders")).toBeInTheDocument();
    await user.click(within(card).getByRole("button", { name: "Get" }));
    await waitFor(async () => expect(await backend.transfers.list()).toHaveLength(1));
    expect(await within(card).findByRole("button", { name: "Queued" })).toBeDisabled();
  });

  it("says on the mod page what a mod's code does, before installing", async () => {
    const { backend } = setup("/discover?mod=marlow/low-tide-traffic");
    const real = backend.catalog.detail.bind(backend.catalog);
    vi.spyOn(backend.catalog, "detail").mockImplementation(async (ident) => ({
      ...(await real(ident)), licence: "GPL-3.0-or-later", permissions: ["hook", "memory.write"], features: { network: true, spawns: false },
      source: { repo: "https://github.com/marlow/wave", commit: "c".repeat(40) },
    }));
    const what = await within(await screen.findByRole("dialog", { name: "Mod details" })).findByRole("region", { name: "What this mod does" });
    expect(within(what).getByRole("heading", { name: "What this mod does" })).toBeInTheDocument();
    expect(within(what).getByText("Hooks into the game's code")).toBeInTheDocument();
    expect(within(what).getByText("Changes the game's memory")).toBeInTheDocument();
    expect(within(what).getByText("Connects to the internet on its own")).toBeInTheDocument();
    expect(within(what).queryByText(/Spawns/)).toBeNull();
    expect(within(what).getByText("GPL-3.0-or-later")).toBeInTheDocument();
    expect(within(what).getByText("cccccccc")).toBeInTheDocument();
  });

  it("hides adult content until the user opts in", async () => {
    setup("/discover");
    await screen.findByRole("region", { name: "Featured mod" });
    expect(screen.queryByText("After Hours Pack")).not.toBeInTheDocument();
  });

  it("offers a retry when offline", async () => {
    setup("/discover", { online: false });
    expect(await screen.findByRole("alert")).toHaveTextContent(/offline/i);
    expect(screen.getByRole("status")).toHaveTextContent(/offline/i);
  });
});

describe("Onboarding", () => {
  it("walks through all steps and then lands on Home", async () => {
    const { user } = setup("/", { onboarded: false });
    expect(await screen.findByRole("heading", { name: "Welcome" })).toBeInTheDocument();
    for (let i = 0; i < 3; i++) await user.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.getByRole("heading", { name: "How launching works" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Finish" }));
    expect(await screen.findByRole("heading", { name: /^Ready(, with warnings| to drive)$/ })).toBeInTheDocument();
  });
});

describe("Workshop", () => {
  it("is gated for guests, and Reset to stock is always offered", async () => {
    const { user } = setup("/workshop");
    expect(await screen.findByRole("heading", { name: "Sign in" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Reset to stock" }));
    expect(await screen.findByText(/Reset to stock\. The game files/)).toBeInTheDocument();
  });

  it("picks screenshots, previews the page live, validates the manifest and publishes a built pack", async () => {
    const { backend, user } = setup("/workshop");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("button", { name: "Choose folder" }));
    expect((await screen.findAllByText(/marlow\/tide-lines/)).length).toBeGreaterThan(0); // the repository is read from the folder
    const coast = await screen.findByRole("button", { name: /screenshots\/coast\.png/ });
    expect(screen.getByRole("button", { name: /raw\/huge\.png/ })).toBeDisabled(); // over 2 MiB
    await user.click(coast);
    expect(coast).toHaveAttribute("aria-pressed", "true");
    await user.click(screen.getByRole("button", { name: "Continue" }));
    expect(await screen.findByText(/pack.json says nothing about the code yet \(see/)).toBeInTheDocument();
    const preview = within(screen.getByLabelText("Preview of the mod page"));
    expect(preview.getByText("Tide Lines")).toBeInTheDocument();
    expect(preview.getByRole("group", { name: "Screenshots" })).toBeInTheDocument();
    const title = screen.getByLabelText("Title");
    await user.clear(title);
    await user.type(title, "Tidal Lines");
    expect(preview.getByText("Tidal Lines")).toBeInTheDocument();
    await user.click(screen.getByRole("tab", { name: /^Description/ }));
    await user.clear(screen.getByLabelText("About this mod")); // it starts with the text players see now
    await user.type(screen.getByLabelText("About this mod"), "Long text here.");
    expect(preview.getByText("Long text here.")).toBeInTheDocument();
    await user.click(screen.getByRole("tab", { name: /^Basics/ }));
    const rev = screen.getByLabelText("Version");
    await user.clear(rev);
    await user.type(rev, "nope");
    expect(await screen.findByText(/Use three numbers with dots/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Continue" })).toBeDisabled();
    await user.clear(rev);
    await user.type(rev, "1.7.0");
    await user.click(screen.getByRole("button", { name: "Continue" }));
    await user.click(await screen.findByRole("button", { name: "Build pack" }));
    await user.click(await screen.findByRole("button", { name: "Add recent commits" }));
    expect(((await screen.findByLabelText("Changelog")) as HTMLTextAreaElement).value).toContain("- Smoother tide lines near the pier");
    await user.type(screen.getByLabelText("Changelog"), "\nFirst cut");
    expect(screen.queryByRole("button", { name: "Publish version" })).toBeNull(); // uploading a pack from a folder is switched off
    const path = screen.getByRole("textbox", { name: "Path of the pack in your repository" }) as HTMLInputElement;
    if (!path.value) await user.type(path, "packs/x-1.7.0.hzpack");
    await user.click(screen.getByRole("button", { name: "Publish from repository" }));
    expect((await screen.findAllByText("In review")).length).toBeGreaterThan(0); // the badge and its place on the review track
    await waitFor(async () => expect((await backend.workshop.gallery("x")).items.map((i) => i.path)).toEqual(["screenshots/coast.png"])); // sent with the version
  });
});

describe("Workshop freshness", () => {
  it("shows the server's current state each time the Workshop is opened, not only after a restart", async () => {
    const { backend, user } = setup("/workshop");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    expect((await screen.findAllByText("Low Tide Traffic")).length).toBeGreaterThan(0);
    // A reviewer decides while the app is open: the server now says "changes requested".
    const now = await backend.workshop.projects();
    const changed = now.map((p) => ({ ...p, versions: p.versions.map((v, i) => (i === 0 ? { ...v, status: "changes_requested" as const, note: "List the textures you reused" } : v)) }));
    vi.spyOn(backend.workshop, "projects").mockResolvedValue(changed);
    await user.click(screen.getByRole("link", { name: "Garage" }));
    await user.click(await screen.findByRole("link", { name: "Workshop" }));
    expect(await screen.findByText("List the textures you reused")).toBeInTheDocument();
  });
});

describe("Workshop mod page text", () => {
  it("is sent for review, shows as waiting until a moderator decides, can be withdrawn, and a turned-down text says why", async () => {
    const { backend, user } = setup("/workshop");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("tab", { name: "Page text" }));
    const card = within(await screen.findByRole("region", { name: "Mod page text" }));
    expect(card.getByText(/a moderator reads each change before players see it/)).toBeInTheDocument();
    const box = card.getByRole("textbox", { name: "Text of the mod page" });
    await user.clear(box);
    await user.type(box, "A brand new text.");
    await user.click(card.getByRole("button", { name: "Send for review" }));
    expect(await card.findByText(/Your new text is waiting for a moderator/)).toBeInTheDocument();
    expect((await backend.workshop.projects())[0]!.pendingDescription).toBe("A brand new text.");

    await user.click(card.getByRole("button", { name: "Withdraw change" }));
    await waitFor(() => expect(card.queryByText(/Your new text is waiting for a moderator/)).toBeNull());
    expect((await backend.workshop.projects())[0]!.pendingDescription).toBeNull();

    // a moderator turned the last text down while the app was open
    const now = await backend.workshop.projects();
    vi.spyOn(backend.workshop, "projects").mockResolvedValue(now.map((p, i) => (i === 0 ? { ...p, descriptionRejected: "Keep it friendly." } : p)));
    await user.click(screen.getByRole("link", { name: "Garage" }));
    await user.click(await screen.findByRole("link", { name: "Workshop" }));
    expect(await screen.findByText("A moderator turned down your last text: Keep it friendly.")).toBeInTheDocument();
  });
});

describe("Workshop publish from a repository", () => {
  it("says right away when the plugin itself is not in the folder", async () => {
    const { backend, user } = setup("/workshop");
    const scan = await backend.workshop.scanFolder("C:/mods/tide-lines");
    const say = (_: string, el: Element | null) => el?.tagName === "P" && (el.textContent ?? "").startsWith("plugin/tide.dll is not in this folder");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("button", { name: "Choose folder" }));
    await screen.findByText("3 files found");
    expect(screen.queryByText(say)).toBeNull();
    vi.spyOn(backend.workshop, "scanFolder").mockResolvedValue({ ...scan, files: ["src/lib.rs", "README.md"] });
    await user.click(screen.getByRole("button", { name: "Choose folder" }));
    expect(await screen.findByText(say)).toBeInTheDocument();
    // a pack.json written by hand can hold anything: the validator reports it, the screen stays
    vi.spyOn(backend.system, "pickFolder").mockResolvedValue("C:/mods/odd"); // no saved draft for this one
    vi.spyOn(backend.workshop, "scanFolder").mockResolvedValue({ ...scan, files: ["a.dll", "b.dll"], draft: { ...(scan.draft as object), entry: { file: "a.dll" } } });
    await user.click(screen.getByRole("button", { name: "Choose folder" }));
    expect(await screen.findByText("2 files found")).toBeInTheDocument();
  });

  it("publishes from a chosen pushed commit and shows the automatic checks while it waits", async () => {
    const { backend, user } = setup("/workshop");
    const fromRepo = vi.spyOn(backend.workshop, "publishFromRepo");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    expect(await screen.findByText("Automatic checks: running")).toBeInTheDocument(); // the beta in review
    await user.click(await screen.findByRole("button", { name: "Choose folder" }));
    await user.click(await screen.findByRole("button", { name: "Continue" }));
    const rev = await screen.findByLabelText("Version");
    await user.clear(rev);
    await user.type(rev, "1.7.0");
    await user.click(screen.getByRole("button", { name: "Continue" }));
    await user.click(await screen.findByRole("button", { name: "Build pack" }));
    await user.type(await screen.findByLabelText("Changelog"), "First cut");
    const pick = await screen.findByLabelText(/Commit to publish from/);
    await user.selectOptions(pick, "9a0c".repeat(10));
    const path = screen.getByLabelText("Path of the pack in your repository");
    if (!(path as HTMLInputElement).value) await user.type(path, "packs/tide-lines-1.7.0.hzpack");
    await user.click(screen.getByRole("button", { name: "Publish from repository" }));
    expect(fromRepo).toHaveBeenCalledWith(expect.objectContaining({ commit: "9a0c".repeat(10) }));
  });

  it("publishes the commit it looked at, not whatever is the latest by then", async () => {
    const { backend, user } = setup("/workshop");
    const fromRepo = vi.spyOn(backend.workshop, "publishFromRepo");
    const status = await backend.workshop.creatorStatus();
    vi.spyOn(backend.workshop, "creatorStatus").mockResolvedValue({ ...status, repos: [{ kind: "github", ref: "marlow/tide-lines", as: "marlow" }] });
    const pushed = vi.spyOn(backend.workshop, "packPushed").mockResolvedValueOnce("").mockResolvedValue("7e57".repeat(10));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("button", { name: "Choose folder" }));
    await user.click(await screen.findByRole("button", { name: "Continue" }));
    const rev = await screen.findByLabelText("Version");
    await user.clear(rev);
    await user.type(rev, "1.7.0");
    await user.click(screen.getByRole("button", { name: "Continue" }));
    await user.click(await screen.findByRole("button", { name: "Build pack" }));
    await user.type(await screen.findByLabelText("Changelog"), "First cut");
    const path = screen.getByLabelText("Path of the pack in your repository");
    if (!(path as HTMLInputElement).value) await user.type(path, "packs/tide-lines-1.7.0.hzpack");
    await user.click(screen.getByRole("button", { name: "Publish from repository" }));
    await user.click(await screen.findByRole("button", { name: "Check again" }));
    expect(fromRepo).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Publish from repository" }));
    await waitFor(() => expect(fromRepo).toHaveBeenCalledWith(expect.objectContaining({ commit: "7e57".repeat(10) })));
    expect(pushed).toHaveBeenCalledTimes(2);
  });

  it("names a repository on a forge that only a newer server knows", async () => {
    const { backend, user } = setup("/workshop");
    const status = await backend.workshop.creatorStatus();
    vi.spyOn(backend.workshop, "creatorStatus").mockResolvedValue({ ...status, role: "user", request: { status: "pending", message: "", link: "", verified: { kind: "sourcehut" as never, ref: "ann/tide", as: "ann" } } });
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    expect(await screen.findByText(/Verified: you own/)).toHaveTextContent("ann/tide (sourcehut, signed in as ann)");
  });
});

describe("Workshop details step", () => {
  async function toDetails() {
    const ctx = setup("/workshop");
    await ctx.user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await ctx.user.click(await screen.findByRole("button", { name: "Choose folder" }));
    await ctx.user.click(await screen.findByRole("button", { name: "Continue" }));
    await screen.findByText(/pack.json says nothing about the code yet \(see/);
    return ctx;
  }

  it("keeps commas while typing a list, marks the field that is wrong and previews the Discover card", async () => {
    const { user } = await toDetails();
    await user.click(screen.getByRole("tab", { name: /^Compatibility/ }));
    const builds = screen.getByLabelText("Game versions");
    await user.clear(builds);
    await user.type(builds, "1.0.0.0, 1.0.1.0");
    expect(builds).toHaveValue("1.0.0.0, 1.0.1.0");
    const preview = within(screen.getByLabelText("Preview of the mod page"));
    expect(preview.getByText("1.0.0.0, 1.0.1.0")).toBeInTheDocument();
    await user.click(screen.getByRole("tab", { name: /^Basics/ }));
    await user.clear(screen.getByLabelText("Topics"));
    await user.type(screen.getByLabelText("Topics"), "Big Waves, night");
    expect(preview.getByText("big-waves")).toBeInTheDocument();
    const rev = screen.getByLabelText("Version");
    await user.clear(rev);
    await user.type(rev, "nope");
    expect(rev).toHaveAttribute("aria-invalid", "true");
    expect(screen.getAllByText(/Use three numbers with dots/)).toHaveLength(1);
    await user.click(screen.getByRole("tab", { name: "Discover card" }));
    expect(within(screen.getByLabelText("Preview of the Discover card")).getByText("Tide Lines")).toBeInTheDocument();
  });

  it("lets the creator tick the game ports the mod works with, and writes them into the manifest", async () => {
    const { user } = await toDetails();
    await user.click(screen.getByRole("tab", { name: /^Compatibility/ }));
    await user.click(await screen.findByRole("checkbox", { name: "larp" }));
    await user.click(screen.getByRole("checkbox", { name: "Port A" }));
    await user.click(screen.getByRole("checkbox", { name: "Port A" }));
    expect(screen.getByRole("checkbox", { name: "larp" })).toBeChecked();
    expect(screen.getByRole("checkbox", { name: "Port A" })).not.toBeChecked();
    expect((screen.getByLabelText("pack.json") as HTMLTextAreaElement).value).toContain('"ports": [\n      "larp"\n    ]');
    await user.click(screen.getByRole("checkbox", { name: "larp" }));
    expect((screen.getByLabelText("pack.json") as HTMLTextAreaElement).value.includes('"requires"')).toBe(false); // nothing ticked: no requires at all
  });

  it("copies the web link of the published mod, which also works without the launcher", async () => {
    const { user } = setup("/workshop");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("button", { name: "Copy link" }));
    expect(await navigator.clipboard.readText()).toBe("https://horizonmods.horizon-gateway.workers.dev/mods/marlow/low-tide-traffic");
  });

  it("offers the folder used last time for the same project", async () => {
    const first = setup("/workshop");
    await first.user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await first.user.click(await screen.findByRole("button", { name: "Choose folder" }));
    await screen.findByText(/files found/);
    cleanup();
    const { user } = setup("/workshop");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("button", { name: "Use again" }));
    expect(await screen.findByText(/3 files found/)).toBeInTheDocument();
  });

  it("an install link opens the mod page and installs nothing by itself", async () => {
    const { backend } = setup("/");
    await screen.findByRole("heading", { name: /^Ready(, with warnings| to drive)$/ });
    const install = vi.spyOn(backend.library, "installFromFile");
    act(() => (backend as unknown as { emit(e: string, p: unknown): void }).emit("deeplink", { kind: "install", ident: "marlow/low-tide-traffic" }));
    expect(await within(await screen.findByRole("dialog", { name: "Mod details" })).findByRole("heading", { name: "Low Tide Traffic" })).toBeInTheDocument();
    expect(install).not.toHaveBeenCalled();
  });

  it("follows a horizon:// link: the Workshop after a proof, a mod page from a shared link", async () => {
    const { backend } = setup("/");
    await screen.findByRole("heading", { name: /^Ready(, with warnings| to drive)$/ });
    const emit = (p: { kind: string; ident?: string }) => (backend as unknown as { emit(e: string, p: unknown): void }).emit("deeplink", p);
    act(() => emit({ kind: "workshop" }));
    await waitFor(() => expect(screen.getByRole("link", { name: "Workshop" })).toHaveAttribute("aria-current", "page"));
    act(() => emit({ kind: "mod", ident: "marlow/low-tide-traffic" }));
    expect(await within(await screen.findByRole("dialog", { name: "Mod details" })).findByRole("heading", { name: "Low Tide Traffic" })).toBeInTheDocument();
    const write = vi.fn(async () => undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText: write }, configurable: true });
    await userEvent.click(within(screen.getByRole("dialog", { name: "Mod details" })).getByRole("button", { name: "Copy link" }));
    expect(write).toHaveBeenCalledWith("https://horizonmods.horizon-gateway.workers.dev/mods/marlow/low-tide-traffic");
    expect(await screen.findByText("Link copied")).toBeInTheDocument();
  });

  it("shows the repository proof to staff who publish too, not only to creators", async () => {
    const { user } = setup("/workshop", { role: "staff", level: "admin" });
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    expect(await screen.findByText("Verify your repository")).toBeInTheDocument();
  });

  it("opens the preview of the mod page as a large window", async () => {
    const { user } = setup("/workshop");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("button", { name: "Choose folder" }));
    await user.click(await screen.findByRole("button", { name: /screenshots\/coast\.png/ }));
    await user.click(screen.getByRole("button", { name: "Continue" }));
    await user.click(await screen.findByRole("button", { name: "Open as a window" }));
    const win = within(screen.getByRole("dialog", { name: "Preview of the mod page" }));
    expect(win.getByRole("img", { name: /Screenshots, 1 of 1/ })).toBeInTheDocument();
  });

  it("lets a creator delete their mod after a confirmation", async () => {
    const { user, backend } = setup("/workshop", { role: "creator" });
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("button", { name: "Delete" }));
    await user.click(within(await screen.findByRole("dialog", { name: /^Delete / })).getByRole("button", { name: "Delete mod" }));
    await waitFor(async () => expect(await backend.workshop.projects()).toHaveLength(0));
  });

  it("lets a creator hide their mod and show it again, without deleting anything", async () => {
    const { user, backend } = setup("/workshop", { role: "creator" });
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("button", { name: "Hide" }));
    const dialog = within(await screen.findByRole("dialog", { name: /^Hide / }));
    expect(dialog.getByText(/already installed keep working/)).toBeInTheDocument();
    await user.click(dialog.getByRole("button", { name: "Hide mod" }));
    expect(await screen.findByText("Hidden")).toBeInTheDocument();
    expect((await backend.workshop.projects())[0]?.hidden).toBe(true);
    await user.click(await screen.findByRole("button", { name: "Show again" }));
    await waitFor(async () => expect((await backend.workshop.projects())[0]?.hidden).toBe(false));
    expect(screen.queryByText("Hidden")).not.toBeInTheDocument();
  });

  it("sends the chosen screenshots on their own, without a new version", async () => {
    const { user } = setup("/workshop");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("button", { name: "Choose folder" }));
    const send = await screen.findByRole("button", { name: "Send screenshots now" });
    expect(send).toBeDisabled();
    await user.click(await screen.findByRole("button", { name: /screenshots\/coast\.png/ }));
    await user.click(send);
    expect(await screen.findByText("Screenshots sent for review")).toBeInTheDocument();
  });

  it("does not let a screenshot with a name the server refuses be chosen", async () => {
    const { user } = setup("/workshop");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("button", { name: "Choose folder" }));
    const tile = await screen.findByRole("button", { name: /128x128@2x\.png/ });
    expect(tile).toBeDisabled();
    expect(within(tile).getByText("Rename the file")).toBeInTheDocument();
  });

  it("lets the chosen screenshots be put in order", async () => {
    const { user } = setup("/workshop");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("button", { name: "Choose folder" }));
    await user.click(await screen.findByRole("button", { name: /screenshots\/coast\.png/ }));
    await user.click(screen.getByRole("button", { name: /screenshots\/night\.png/ }));
    const order = within(screen.getByRole("list", { name: "Order of the screenshots" }));
    expect(order.getAllByRole("listitem").map((li) => li.textContent)).toEqual([expect.stringContaining("1. coast.png"), expect.stringContaining("2. night.png")]);
    await user.click(screen.getByRole("button", { name: "Move screenshots/night.png earlier" }));
    expect(order.getAllByRole("listitem").map((li) => li.textContent)).toEqual([expect.stringContaining("1. night.png"), expect.stringContaining("2. coast.png")]);
  });

  it("keeps dependencies in one section, from HorizonMods and from elsewhere, and counts them", async () => {
    const { user } = await toDetails();
    await user.click(screen.getByRole("tab", { name: "Dependencies" }));
    await user.type(screen.getByLabelText("Needs these mods"), "marlow/sea-mist");
    await user.click(screen.getByRole("button", { name: "Add a requirement" }));
    expect(screen.getByRole("tab", { name: /^Dependencies ?\(2\) ?\(fix\)/ })).toHaveAttribute("aria-selected", "true");
    await user.type(screen.getByLabelText("Requirement 1: name"), "VISE");
    await user.type(screen.getByLabelText("Requirement 1: address"), "https://github.com/someone/vise");
    expect(screen.getByRole("tab", { name: /^Dependencies ?\(2\)$/ })).toBeInTheDocument();
  });

  it("offers matching mods while a dependency is typed", async () => {
    const { user } = await toDetails();
    await user.click(screen.getByRole("tab", { name: /^Dependencies/ }));
    const field = screen.getByLabelText("Needs these mods");
    await user.type(field, "marlow/sea, gulf");
    await user.click(await screen.findByRole("button", { name: /Gulf Coast Dusk/ }));
    expect(field).toHaveValue("marlow/sea, nova-ridge/gulf-coast-dusk");
  });

  it("lets the creator read and answer comments in the Workshop", async () => {
    const { user, backend } = setup("/workshop", { role: "creator" });
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await backend.catalog.addComment("marlow/low-tide-traffic", "Does it work at night?");
    await user.click(await screen.findByRole("tab", { name: /^Comments/ }));
    expect(await screen.findByText("Does it work at night?")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: /^Bug reports/ }));
    expect(await screen.findByText("No bug reports.")).toBeInTheDocument();
  });

  it("says which section holds a problem", async () => {
    const { user } = await toDetails();
    await user.clear(screen.getByLabelText("Title"));
    expect(screen.getByRole("tab", { name: /^Basics ?\(fix\)/ })).toBeInTheDocument();
    expect(screen.getByText("Fix the marked fields to continue: Basics.")).toBeInTheDocument();
  });

  it("restores unsaved edits when the same folder is chosen again", async () => {
    const { user } = await toDetails();
    const title = screen.getByLabelText("Title");
    await user.clear(title);
    await user.type(title, "Edited Title");
    await user.click(screen.getAllByRole("button", { name: "Back" }).at(-1)!);
    await user.click(screen.getByRole("button", { name: "Choose folder" }));
    await user.click(await screen.findByRole("button", { name: "Continue" }));
    expect(await screen.findByLabelText("Title")).toHaveValue("Edited Title");
    expect(screen.getByText(/earlier edits for this folder were restored/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Start from the folder again" }));
    expect(screen.getByLabelText("Title")).toHaveValue("Tide Lines");
  });
});

describe("Discover filters", () => {
  it("can be cleared in one press when nothing matches", async () => {
    const { user } = setup("/discover");
    const search = await screen.findByPlaceholderText("Search mods");
    await user.type(search, "zzzzzz");
    await user.click(await screen.findByRole("button", { name: "Clear filters" }));
    expect(search).toHaveValue("");
    expect((await screen.findAllByText("Gulf Coast Dusk")).length).toBeGreaterThan(0);
  });
});

describe("Workshop import", () => {
  it("fills the builder from a repository address", async () => {
    const { user } = setup("/workshop");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.type(await screen.findByLabelText("Repository address"), "github.com/marlow/tide-lines");
    await user.click(screen.getByRole("button", { name: "Import" }));
    expect(await screen.findByText(/3 files found/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Continue" }));
    expect(await screen.findByText(/pack.json says nothing about the code yet \(see/)).toBeInTheDocument();
  });
});

describe("Files that go into the pack", () => {
  it("builds with the readme left out by default and the folders the creator unticked", async () => {
    const { backend, user } = setup("/workshop");
    const build = vi.spyOn(backend.workshop, "buildPack");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("button", { name: "Choose folder" }));
    await screen.findByText(/3 files found/);
    await user.click(screen.getByText(/Choose the files that go into the pack/));
    await user.click(screen.getByRole("checkbox", { name: "Include assets/" }));
    await user.click(screen.getByRole("button", { name: "Continue" }));
    await user.click(await screen.findByRole("button", { name: "Continue" }));
    await user.click(await screen.findByRole("button", { name: "Build pack" }));
    await screen.findByText(/Built/);
    expect(build).toHaveBeenCalledWith(expect.any(String), expect.anything(), expect.arrayContaining(["README.md", "assets/"]));
    expect((build.mock.calls[0]![2] as string[]).includes("plugin/")).toBe(false);
  });
});

describe("Repository proof for an approved creator", () => {
  it("asks for the repository, then shows it as verified", async () => {
    const { user } = setup("/workshop");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    expect(await screen.findByRole("button", { name: "Verify repository" })).toBeDisabled();
    await user.type(screen.getByLabelText("Repository to verify"), "https://github.com/ThunRamiel/LocalTorrent");
    await user.click(screen.getByRole("button", { name: "Verify with GitHub" }));
    expect(await screen.findByText(/you own/)).toHaveTextContent("ThunRamiel/LocalTorrent");
  });

  it("names the forge from the address: GitLab projects in groups and Codeberg repositories", async () => {
    const { user } = setup("/workshop");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByText("Verify your repository"));
    const address = await screen.findByLabelText("Repository to verify");
    await user.type(address, "https://gitlab.com/lights/sub/glow/-/tree/main");
    expect(screen.getByRole("button", { name: "Verify with GitLab" })).toBeEnabled(); // a page inside the project stands for the project
    await user.clear(address);
    await user.type(address, "https://gitlab.com/lights/sub/glow");
    expect(screen.getByText(/Maintainer or Owner/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Verify with GitLab" }));
    expect(await screen.findByText(/you own/)).toHaveTextContent("lights/sub/glow (GitLab, signed in as marlow)");
    await user.click(screen.getByText("Add another repository"));
    await user.type(screen.getByLabelText("Repository to verify"), "https://codeberg.org/cora/glow");
    await user.click(screen.getByRole("button", { name: "Verify with Codeberg" }));
    await waitFor(() => expect(screen.getAllByText(/Verified: you own/)).toHaveLength(2));
    expect(screen.getByText("cora/glow").closest("li")).toHaveTextContent("cora/glow (Codeberg, signed in as marlow)");
    await user.click(screen.getByRole("button", { name: "Remove lights/sub/glow" }));
    await waitFor(() => expect(screen.getAllByText(/Verified: you own/)).toHaveLength(1));
  });
});

describe("Several verified repositories", () => {
  it("adds a second repository next to the first, and takes one off the list", async () => {
    const { user } = setup("/workshop");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByText("Verify your repository"));
    await user.type(screen.getByLabelText("Repository to verify"), "https://github.com/ThunRamiel/maps");
    await user.click(screen.getByRole("button", { name: "Verify with GitHub" }));
    expect(await screen.findByText(/you own/)).toHaveTextContent("ThunRamiel/maps");
    await user.click(screen.getByText("Add another repository"));
    await user.type(screen.getByLabelText("Repository to verify"), "https://github.com/ThunRamiel/weather");
    await user.click(screen.getByRole("button", { name: "Verify with GitHub" }));
    await waitFor(() => expect(screen.getAllByText(/Verified: you own/)).toHaveLength(2));
    await user.click(screen.getByRole("button", { name: "Remove ThunRamiel/maps" }));
    await waitFor(() => expect(screen.getAllByText(/Verified: you own/)).toHaveLength(1));
    expect(screen.getByText(/Verified: you own/)).toHaveTextContent("ThunRamiel/weather");
  });
});

describe("Creator application", () => {
  it("asks a plain user to apply, then shows the application as waiting", async () => {
    const { user } = setup("/workshop", { role: "user" });
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    expect(await screen.findByRole("heading", { name: "Become a creator" })).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "Start your first project" })).not.toBeInTheDocument();
    const send = screen.getByRole("button", { name: "Send application" });
    expect(send).toBeDisabled();
    await user.type(screen.getByLabelText(/What do you make/), "Lighting mods for the Gulf Coast, two finished packs.");
    expect(send).toBeDisabled(); // the link is required
    await user.type(screen.getByLabelText("Link to your work"), "https://github.com/marlow/tide-lines");
    await user.click(send);
    expect(await screen.findByText("Your application is waiting for a reviewer.")).toBeInTheDocument();
    await user.type(screen.getByLabelText("Radicle repository id"), "rad:z3gqcJUoA1n9HaHKufZs5FCSGazv5");
    await user.click(screen.getByRole("button", { name: "Sign and verify" }));
    expect(await screen.findByText(/Verified: you own/)).toBeInTheDocument();
  });

  it("picks up a verification finished elsewhere, such as a GitHub sign-in in the browser, without a click", async () => {
    const { backend, user } = setup("/workshop", { role: "user" });
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.type(await screen.findByLabelText("Link to your work"), "https://github.com/marlow/tide-lines");
    await user.type(screen.getByLabelText(/What do you make/), "Lighting mods for the Gulf Coast, two finished packs.");
    await user.click(screen.getByRole("button", { name: "Send application" }));
    expect(await screen.findByText("Your application is waiting for a reviewer.")).toBeInTheDocument();
    await backend.workshop.verifyRadicle("rad:z3gqcJUoA1n9HaHKufZs5FCSGazv5", ""); // the server records it while the user is in the browser
    expect(await screen.findByText(/Verified: you own/, undefined, { timeout: 6000 })).toBeInTheDocument();
  });
});

describe("Withdrawing a version", () => {
  it("asks why, then withdraws a published version", async () => {
    const { backend, user } = setup("/workshop");
    const withdraw = vi.spyOn(backend.workshop, "withdrawVersion");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("tab", { name: /^Versions/ }));
    await user.click(await screen.findByRole("button", { name: "Withdraw 1.4.2…" }));
    const send = screen.getByRole("button", { name: "Withdraw version" });
    expect(send).toBeDisabled();
    await user.type(screen.getByLabelText(/Why withdraw 1.4.2/), "Crashes on load");
    await user.click(send);
    expect(withdraw).toHaveBeenCalledWith("marlow/low-tide-traffic", "1.4.2", "Crashes on load");
    await waitFor(() => expect(screen.queryByRole("button", { name: "Withdraw 1.4.2…" })).not.toBeInTheDocument());
    expect(screen.queryByRole("button", { name: "Withdraw 1.4.1…" })).toBeInTheDocument();
  });
  it("deletes a version still in review, after saying what that does (issue 77)", async () => {
    const { backend, user } = setup("/workshop");
    const del = vi.spyOn(backend.workshop, "deleteVersion");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("tab", { name: /^Versions/ }));
    expect(screen.queryByRole("button", { name: "Delete 1.4.2…" })).toBeNull(); // published: withdrawn, not deleted
    await user.click(await screen.findByRole("button", { name: "Delete 1.5.0-beta.1…" }));
    expect(screen.getByText(/the pack you uploaded for it from the server/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Delete version" }));
    expect(del).toHaveBeenCalledWith("marlow/low-tide-traffic", "1.5.0-beta.1");
    await waitFor(() => expect(screen.queryByRole("button", { name: "Delete 1.5.0-beta.1…" })).not.toBeInTheDocument());
  });
});

describe("18+", () => {
  const signIn = async (opts: Parameters<typeof setup>[1] = {}) => {
    const { user, backend } = setup("/", opts);
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    return { user, backend };
  };
  const giveBirth = async (user: Awaited<ReturnType<typeof signIn>>["user"], month: string, year: string) => {
    const dialog = await screen.findByRole("dialog", { name: "When were you born?" });
    await user.selectOptions(within(dialog).getByLabelText("Month"), month);
    await user.type(within(dialog).getByLabelText("Year"), year);
    await user.click(within(dialog).getByRole("button", { name: "Save" }));
  };

  /** Settings, then the 18+ switch: the first time, that is what asks for the date of birth. */
  const turnOnAdult = async (user: Awaited<ReturnType<typeof signIn>>["user"]) => {
    await user.click(screen.getByRole("link", { name: "Settings" }));
    await user.click(await screen.findByRole("switch", { name: "Show adult content in Discover" }));
  };

  it("does not ask at sign-in, asks when 18+ content is turned on, and Cancel leaves it off", async () => {
    const { user } = await signIn();
    await user.click(await screen.findByRole("link", { name: "Settings" }));
    expect(screen.queryByRole("dialog", { name: "When were you born?" })).not.toBeInTheDocument();
    const sw = await screen.findByRole("switch", { name: "Show adult content in Discover" });
    expect(sw).toBeEnabled();
    await user.click(sw);
    const dialog = await screen.findByRole("dialog", { name: "When were you born?" });
    expect(within(dialog).getByRole("button", { name: "Save" })).toBeDisabled();
    await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog", { name: "When were you born?" })).not.toBeInTheDocument();
    expect(screen.getByRole("switch", { name: "Show adult content in Discover" })).toHaveAttribute("aria-checked", "false");
    await user.click(screen.getByRole("switch", { name: "Show adult content in Discover" }));
    expect(await screen.findByRole("dialog", { name: "When were you born?" })).toBeInTheDocument(); // asked again
  });

  it("does not accept a month that has not happened yet", async () => {
    const { user } = await signIn();
    await turnOnAdult(user);
    const dialog = await screen.findByRole("dialog", { name: "When were you born?" });
    await user.selectOptions(within(dialog).getByLabelText("Month"), "December");
    await user.type(within(dialog).getByLabelText("Year"), String(new Date().getFullYear() + 1));
    expect(within(dialog).getByRole("button", { name: "Save" })).toBeDisabled();
  });

  it("keeps the adult-content switch off and locked for a minor", async () => {
    const { user } = await signIn();
    await turnOnAdult(user);
    await giveBirth(user, "January", String(new Date().getFullYear() - 15));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "When were you born?" })).not.toBeInTheDocument());
    const sw = screen.getByRole("switch", { name: "Show adult content in Discover" });
    expect(sw).toBeDisabled();
    expect(sw).toHaveAttribute("aria-checked", "false");
    expect(screen.getByText("Only for accounts aged 18 or older.")).toBeInTheDocument();
  });

  it("turns it on for an adult right after the date of birth, and shows 18+ mods", async () => {
    const { user } = await signIn();
    await turnOnAdult(user);
    await giveBirth(user, "January", String(new Date().getFullYear() - 30));
    await waitFor(() => expect(screen.getByRole("switch", { name: "Show adult content in Discover" })).toHaveAttribute("aria-checked", "true"));
    await user.click(screen.getByRole("link", { name: "Discover" }));
    expect((await screen.findAllByText("18+")).length).toBeGreaterThan(0);
  });

  it("does not show the switch as on for an account without a date of birth, even when it was on for another account on this PC", async () => {
    const { user, backend } = setup("/");
    void backend.settings.update({ nsfw: true }); // left on by someone else who used this PC, before the app reads its settings
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("link", { name: "Settings" }));
    const sw = await screen.findByRole("switch", { name: "Show adult content in Discover" });
    await waitFor(() => expect(sw).toBeEnabled());
    expect(sw).toHaveAttribute("aria-checked", "false");
    await user.click(sw);
    expect(await screen.findByRole("dialog", { name: "When were you born?" })).toBeInTheDocument();
  });

  it("keeps the switch locked for guests", async () => {
    const { user } = setup("/");
    await user.click(await screen.findByRole("link", { name: "Settings" }));
    expect(await screen.findByRole("switch", { name: "Show adult content in Discover" })).toBeDisabled();
    expect(screen.getByText("Sign in to see mods marked 18+.")).toBeInTheDocument();
  });
});

describe("Palette", () => {
  it("opens with Ctrl+K and navigates", async () => {
    const { user } = setup();
    await screen.findByRole("heading", { name: /^Ready(, with warnings| to drive)$/ });
    await user.keyboard("{Control>}k{/Control}");
    const box = screen.getByRole("combobox", { name: /Search commands/ });
    expect(box).toHaveFocus();
    await user.type(box, "transf{Enter}");
    expect(await screen.findByRole("heading", { name: "Transfers" })).toBeInTheDocument();
  });
});

describe("Messages the launcher left", () => {
  it("shows each one once, as a notification that stays until closed", async () => {
    const { backend, user } = setup("/");
    backend.notices.push({ id: 1, kind: "revoked", body: "Switched off because HorizonMods moderators revoked it: marshlight/storm-surge.", createdAt: "2026-12-18T01:55:00Z" });
    const read = vi.spyOn(backend.system, "noticesRead");
    await waitFor(() => {
      window.dispatchEvent(new Event("focus"));
      expect(screen.getByText(/moderators revoked it: marshlight\/storm-surge/)).toBeInTheDocument();
    });
    await waitFor(() => expect(read).toHaveBeenCalledWith([1]));
    window.dispatchEvent(new Event("focus"));
    await new Promise((r) => setTimeout(r, 50));
    const shown = screen.getAllByText(/moderators revoked it/);
    expect(shown).toHaveLength(1);
    await user.click(within(shown[0]!.closest(".toast") as HTMLElement).getByRole("button", { name: "Dismiss notification" }));
    await waitFor(() => expect(screen.queryByText(/moderators revoked it/)).not.toBeInTheDocument()); // it folds away first
  });
});


describe("Updates", () => {
  const report = (policy: "auto" | "notify" | "never") => ({
    checkedAt: "2026-12-20T00:00:00Z",
    mods: [
      { ident: "kestrel/neon-pavement", from: "2.0.0", to: "2.1.0", policy, compatible: true },
      { ident: "tern/cypress-textures", from: "0.3.0", to: "0.4.0", policy: "notify" as const, compatible: true },
    ],
    app: { current: "0.1.0", available: null, forced: false },
  });

  it("leaves a mod set to Never out of Update all compatible (issue 72)", async () => {
    const backend = new MockBackend({ simulate: false });
    vi.spyOn(backend.updates, "check").mockResolvedValue(report("never"));
    const apply = vi.spyOn(backend.updates, "applyMod").mockResolvedValue({} as never);
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/updates"]}><App backend={backend} /></MemoryRouter>);
    expect(await screen.findByText(/2 ready to install · 1 set to Never/)).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Update all compatible" }));
    await waitFor(() => expect(apply).toHaveBeenCalledTimes(1));
    expect(apply).toHaveBeenCalledWith("tern/cypress-textures");
    expect(await screen.findByText("1 update added to Transfers")).toBeTruthy();
  });

  it("says how many went to Transfers when one of them fails (issue 73)", async () => {
    const backend = new MockBackend({ simulate: false });
    vi.spyOn(backend.updates, "check").mockResolvedValue(report("notify"));
    vi.spyOn(backend.updates, "applyMod").mockImplementation(async (ident) => { if (ident === "kestrel/neon-pavement") throw new Error("No such mod."); return {} as never; });
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/updates"]}><App backend={backend} /></MemoryRouter>);
    await user.click(await screen.findByRole("button", { name: "Update all compatible" }));
    expect(await screen.findByText("No such mod.")).toBeTruthy();
    expect(await screen.findByText(/1 of 2 updates added to Transfers/)).toBeTruthy();
    expect(screen.queryByText("Updates added to Transfers")).toBeNull();
  });
});

describe("a session the server ended", () => {
  /** What the launcher does when the server refuses the saved session. */
  const end = (b: MockBackend) => {
    b.acct = { kind: "guest" };
    b.notices.push({ id: 7, kind: "account", body: "You've been logged out. Sign in again to use your account.", createdAt: "2026-12-22T10:00:00Z" });
    b.emit("account", b.acct);
  };

  it("while the app starts: it says so and offers to sign in, instead of looking signed in", async () => {
    const backend = new MockBackend({ onboarded: true });
    await backend.account.signIn();
    const projects = backend.workshop.projects;
    vi.spyOn(backend.workshop, "projects").mockImplementationOnce(async () => {
      await new Promise((r) => setTimeout(r, 50)); // the server's answer comes after the saved account was read
      end(backend);
      return projects();
    });
    const store = createAppStore(backend);
    await store.getState().refresh();
    await waitFor(() => expect(store.getState().account).toEqual({ kind: "guest" }));
    render(<MemoryRouter initialEntries={["/sign-in"]}><App backend={backend} /></MemoryRouter>);
    expect(await screen.findByText(/You've been logged out/)).toBeInTheDocument();
  });

  it("while it is open and nobody uses it: coming back to the window is enough to see it", async () => {
    const backend = new MockBackend({ onboarded: true });
    await backend.account.signIn();
    render(<MemoryRouter initialEntries={["/sign-in"]}><App backend={backend} /></MemoryRouter>);
    await screen.findByRole("button", { name: "Sign out everywhere" });
    const notes = vi.spyOn(backend.catalog, "notes").mockImplementation(async () => { end(backend); throw new Error("Invalid or expired token."); });
    window.dispatchEvent(new Event("focus"));
    expect(await screen.findByText(/You've been logged out/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Sign out everywhere" })).toBeNull();
    expect(notes).toHaveBeenCalledTimes(1);
  });

  it("while it is open: it says so at once, and only once", async () => {
    const backend = new MockBackend({ onboarded: true });
    await backend.account.signIn();
    render(<MemoryRouter initialEntries={["/sign-in"]}><App backend={backend} /></MemoryRouter>);
    await screen.findByRole("button", { name: "Sign out everywhere" });
    act(() => end(backend));
    expect(await screen.findByText(/You've been logged out/)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Sign out everywhere" })).toBeNull();
    window.dispatchEvent(new Event("focus"));
    await new Promise((r) => setTimeout(r, 50));
    expect(screen.getAllByText(/You've been logged out/)).toHaveLength(1);
  });
});

describe("Progress brought along", () => {
  it("onboarding lists old save folders and protects the chosen one at once", async () => {
    const { user, backend } = setup("/onboarding");
    for (let i = 0; i < 2; i++) await user.click(await screen.findByRole("button", { name: "Next" }));
    await user.click(await screen.findByRole("button", { name: /^Protect C:/ }));
    expect(await screen.findByText(/Copies are on for/)).toBeInTheDocument();
    expect((await backend.saves.get()).snapshots).toHaveLength(1);
  });
  it("exports from Settings", async () => {
    const { user, backend } = setup("/settings", { onboarded: true });
    await backend.saves.protect("C:\\Saves");
    await user.click(await screen.findByRole("button", { name: "Export my saves" }));
    expect(await screen.findByText(/HorizonMods-saves-/)).toBeInTheDocument();
  });
});

describe("Browsing bundles", () => {
  it("lists the public sets and opens one", async () => {
    const { user } = setup("/discover", { onboarded: true });
    await user.click(await screen.findByRole("button", { name: "Browse bundles" }));
    await user.click(await screen.findByRole("button", { name: "Open the bundle Night Drive" }));
    expect(await screen.findByRole("heading", { name: "Night Drive" })).toBeInTheDocument();
  });
});

describe("Sequence with the mouse", () => {
  it("moves a row by pressing on it and letting go over another", async () => {
    const { backend } = setup("/sequence", { onboarded: true });
    const rows = within(await screen.findByRole("list", { name: "Load sequence" })).getAllByRole("listitem");
    const before = (await backend.sequence.get()).order;
    fireEvent.pointerDown(rows[0]!, { button: 0 });
    fireEvent.pointerEnter(rows[2]!);
    fireEvent.pointerUp(rows[2]!);
    await waitFor(async () => expect((await backend.sequence.get()).order.indexOf(before[0]!)).toBe(2));
  });
});

describe("after a game with mods closes", () => {
  it("asks whether it crashed, as the launcher reports it: the idle state no longer names the mode", async () => {
    const backend = new MockBackend({ onboarded: true });
    vi.spyOn(backend.launcher, "get").mockResolvedValue({ ...(await backend.launcher.get()), exe: "/opt/port/run" });
    render(<MemoryRouter><App backend={backend} /></MemoryRouter>);
    await screen.findByRole("region", { name: "Game status" });
    const emit = (launch: object) => act(() => (backend as unknown as { emit(n: string, v: object): void }).emit("launch", launch));
    await emit({ phase: "running", mode: "modded", message: "", suspect: null });
    await emit({ phase: "idle", mode: null, message: "", suspect: null });
    expect(await screen.findByText(/Did the game crash\?/)).toBeInTheDocument();
  });
});
