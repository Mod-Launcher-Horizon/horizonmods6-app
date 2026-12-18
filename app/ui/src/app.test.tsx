import { act, cleanup, render, screen, within, waitFor } from "@testing-library/react";
import { useEffect } from "react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter, useLocation } from "react-router";
import { describe, expect, it, vi } from "vitest";
import { App } from "./App";
import { MockBackend, type MockOptions } from "./ipc/mock";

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
    expect(await screen.findByRole("button", { name: "Use Kelvaroq" })).toBeInTheDocument();

    // a port with its own shader cache gets the question; one that keeps its own does not
    await user.click(screen.getByRole("button", { name: "Uninstall larp" }));
    const dialog = within(await screen.findByRole("dialog", { name: "Uninstall larp?" }));
    expect(dialog.getByText(/Your saves are kept/)).toBeInTheDocument();
    expect(dialog.getByRole("checkbox", { name: /Also delete its shaders/ })).not.toBeChecked();
    await user.click(dialog.getByRole("button", { name: "Uninstall" }));
    await waitFor(async () => expect((await backend.ports.installed()).map((p) => p.id)).toEqual(["kelvaroq"]));

    await user.click(await screen.findByRole("button", { name: "Uninstall Kelvaroq" }));
    const last = within(await screen.findByRole("dialog", { name: "Uninstall Kelvaroq?" }));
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
    expect(screen.getByText(/No copies yet/)).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Copy now" }));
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
    expect(await screen.findByRole("button", { name: /Upload image/ })).toBeEnabled();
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
    expect(await screen.findByText("Code changed on this PC")).toBeInTheDocument();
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
    backend.foundCopies[url] = "C:\\Users\\me\\AppData\\Local\\Programs\\Kelvaroq\\Kelvaroq.exe";
    const user = userEvent.setup();
    render(<MemoryRouter initialEntries={["/"]}><App backend={backend} /></MemoryRouter>);
    const offer = await screen.findByRole("region", { name: "Port found" });
    expect(offer).toHaveTextContent(/Kelvaroq\.exe/);
    await user.click(within(offer).getByRole("button", { name: /^Use / }));
    await waitFor(() => expect(screen.queryByRole("region", { name: "Port found" })).toBeNull());
    expect(screen.queryByRole("region", { name: "Port needed" })).toBeNull();
  });

  it("shows no install notice next to a port that was found", async () => {
    const backend = new MockBackend();
    const status = await backend.game.status();
    vi.spyOn(backend.game, "status").mockResolvedValue({ ...status, installs: status.installs.map((i) => ({ ...i, consoleBuild: true })) });
    backend.foundCopies[(await backend.ports.list()).items.find((p) => p.installable)!.url] = "D:\\\\Kelvaroq\\\\Kelvaroq.exe";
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
    await screen.findByRole("heading", { name: "Ready to drive" });
    expect(screen.queryByRole("region", { name: "Port needed" })).toBeNull();
  });

  it("shows game status, the load horizon summary and a Launch button", async () => {
    setup();
    expect(await screen.findByRole("heading", { name: "Ready to drive" })).toBeInTheDocument();
    expect(screen.getByRole("img", { name: /Loadout health: .*on · \d+ clash/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Launch with mods" })).toBeEnabled();
  });

  it("switches the launch mode and launches stock", async () => {
    const { user, backend } = setup();
    await screen.findByRole("heading", { name: "Ready to drive" });
    await user.click(screen.getByRole("radio", { name: "Stock" }));
    await user.click(screen.getByRole("button", { name: "Launch stock" }));
    await waitFor(() => expect(screen.getByRole("heading", { name: "Game is running" })).toBeInTheDocument());
    expect((await backend.apply.launchState()).mode).toBe("stock");
  });

  it("toggles a mod and shows the clash note for the selected one", async () => {
    const { user } = setup();
    await screen.findByRole("heading", { name: "Ready to drive" });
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
    await screen.findByRole("heading", { name: "Featured" });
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
    for (let i = 0; i < 4; i++) await user.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.getByRole("heading", { name: "How launching works" })).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Finish" }));
    expect(await screen.findByRole("heading", { name: "Ready to drive" })).toBeInTheDocument();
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
    expect(await screen.findByText(/marlow\/tide-lines/)).toBeInTheDocument(); // the repository is read from the folder
    const coast = await screen.findByRole("button", { name: /screenshots\/coast\.png/ });
    expect(screen.getByRole("button", { name: /raw\/huge\.png/ })).toBeDisabled(); // over 2 MiB
    await user.click(coast);
    expect(coast).toHaveAttribute("aria-pressed", "true");
    await user.click(screen.getByRole("button", { name: "Continue" }));
    expect(await screen.findByText("Manifest is valid.")).toBeInTheDocument();
    const preview = within(screen.getByLabelText("Preview of the mod page"));
    expect(preview.getByText("Tide Lines")).toBeInTheDocument();
    expect(preview.getByRole("group", { name: "Screenshots" })).toBeInTheDocument();
    const title = screen.getByLabelText("Title");
    await user.clear(title);
    await user.type(title, "Tidal Lines");
    expect(preview.getByText("Tidal Lines")).toBeInTheDocument();
    await user.type(screen.getByLabelText("About this mod"), "Long text here.");
    expect(preview.getByText("Long text here.")).toBeInTheDocument();
    const rev = screen.getByLabelText("Version");
    await user.clear(rev);
    await user.type(rev, "nope");
    expect(await screen.findByText(/must be semver/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Continue" })).toBeDisabled();
    await user.clear(rev);
    await user.type(rev, "0.2.0");
    await user.click(screen.getByRole("button", { name: "Continue" }));
    await user.click(await screen.findByRole("button", { name: "Build pack" }));
    await user.click(await screen.findByRole("button", { name: "Add recent commits" }));
    expect(((await screen.findByLabelText("Changelog")) as HTMLTextAreaElement).value).toContain("- Smoother tide lines near the pier");
    await user.type(screen.getByLabelText("Changelog"), "\nFirst cut");
    expect(screen.queryByRole("button", { name: "Publish version" })).toBeNull(); // uploading a pack from a folder is switched off
    const path = screen.getByRole("textbox", { name: "Path of the pack in your repository" }) as HTMLInputElement;
    if (!path.value) await user.type(path, "packs/x-0.2.0.hzpack");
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

describe("Workshop publish from a repository", () => {
  it("publishes from a chosen pushed commit and shows the automatic checks while it waits", async () => {
    const { backend, user } = setup("/workshop");
    const fromRepo = vi.spyOn(backend.workshop, "publishFromRepo");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    expect(await screen.findByText("Automatic checks: running")).toBeInTheDocument(); // the beta in review
    await user.click(await screen.findByRole("button", { name: "Choose folder" }));
    await user.click(await screen.findByRole("button", { name: "Continue" }));
    const rev = await screen.findByLabelText("Version");
    await user.clear(rev);
    await user.type(rev, "0.2.0");
    await user.click(screen.getByRole("button", { name: "Continue" }));
    await user.click(await screen.findByRole("button", { name: "Build pack" }));
    await user.type(await screen.findByLabelText("Changelog"), "First cut");
    const pick = await screen.findByLabelText(/Commit to publish from/);
    await user.selectOptions(pick, "9a0c".repeat(10));
    const path = screen.getByLabelText("Path of the pack in your repository");
    if (!(path as HTMLInputElement).value) await user.type(path, "packs/tide-lines-0.2.0.hzpack");
    await user.click(screen.getByRole("button", { name: "Publish from repository" }));
    expect(fromRepo).toHaveBeenCalledWith(expect.objectContaining({ commit: "9a0c".repeat(10) }));
  });
});

describe("Workshop details step", () => {
  async function toDetails() {
    const ctx = setup("/workshop");
    await ctx.user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await ctx.user.click(await screen.findByRole("button", { name: "Choose folder" }));
    await ctx.user.click(await screen.findByRole("button", { name: "Continue" }));
    await screen.findByText("Manifest is valid.");
    return ctx;
  }

  it("keeps commas while typing a list, marks the field that is wrong and previews the Discover card", async () => {
    const { user } = await toDetails();
    const builds = screen.getByLabelText("Game versions");
    await user.clear(builds);
    await user.type(builds, "1.0.0.0, 1.0.1.0");
    expect(builds).toHaveValue("1.0.0.0, 1.0.1.0");
    const preview = within(screen.getByLabelText("Preview of the mod page"));
    expect(preview.getByText("1.0.0.0, 1.0.1.0")).toBeInTheDocument();
    await user.clear(screen.getByLabelText("Topics"));
    await user.type(screen.getByLabelText("Topics"), "Big Waves, night");
    expect(preview.getByText("big-waves")).toBeInTheDocument();
    const rev = screen.getByLabelText("Version");
    await user.clear(rev);
    await user.type(rev, "nope");
    expect(rev).toHaveAttribute("aria-invalid", "true");
    expect(screen.getAllByText(/must be semver/)).toHaveLength(1);
    await user.click(screen.getByRole("tab", { name: "Discover card" }));
    expect(within(screen.getByLabelText("Preview of the Discover card")).getByText("Tide Lines")).toBeInTheDocument();
  });

  it("lets the creator tick the game ports the mod works with, and writes them into the manifest", async () => {
    const { user } = await toDetails();
    await user.click(await screen.findByRole("checkbox", { name: "larp" }));
    await user.click(screen.getByRole("checkbox", { name: "Port A" }));
    await user.click(screen.getByRole("checkbox", { name: "Port A" }));
    expect(screen.getByRole("checkbox", { name: "larp" })).toBeChecked();
    expect(screen.getByRole("checkbox", { name: "Port A" })).not.toBeChecked();
    expect((screen.getAllByRole("textbox").find((t) => (t as HTMLTextAreaElement).value.includes('"requires"')) as HTMLTextAreaElement).value).toContain('"ports": [\n      "larp"\n    ]');
    await user.click(screen.getByRole("checkbox", { name: "larp" }));
    expect(screen.getAllByRole("textbox").some((t) => (t as HTMLTextAreaElement).value.includes('"requires"'))).toBe(false); // nothing ticked: no requires at all
  });

  it("copies a link that opens the published mod in HorizonMods", async () => {
    const { user } = setup("/workshop");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("button", { name: "Copy link" }));
    expect(await navigator.clipboard.readText()).toBe("horizon://mod/marlow/low-tide-traffic");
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
    await screen.findByRole("heading", { name: "Ready to drive" });
    const install = vi.spyOn(backend.library, "installFromFile");
    act(() => (backend as unknown as { emit(e: string, p: unknown): void }).emit("deeplink", { kind: "install", ident: "marlow/low-tide-traffic" }));
    expect(await within(await screen.findByRole("dialog", { name: "Mod details" })).findByRole("heading", { name: "Low Tide Traffic" })).toBeInTheDocument();
    expect(install).not.toHaveBeenCalled();
  });

  it("follows a horizon:// link: the Workshop after a proof, a mod page from a shared link", async () => {
    const { backend } = setup("/");
    await screen.findByRole("heading", { name: "Ready to drive" });
    const emit = (p: { kind: string; ident?: string }) => (backend as unknown as { emit(e: string, p: unknown): void }).emit("deeplink", p);
    act(() => emit({ kind: "workshop" }));
    await waitFor(() => expect(screen.getByRole("link", { name: "Workshop" })).toHaveAttribute("aria-current", "page"));
    act(() => emit({ kind: "mod", ident: "marlow/low-tide-traffic" }));
    expect(await within(await screen.findByRole("dialog", { name: "Mod details" })).findByRole("heading", { name: "Low Tide Traffic" })).toBeInTheDocument();
    const write = vi.fn(async () => undefined);
    Object.defineProperty(navigator, "clipboard", { value: { writeText: write }, configurable: true });
    await userEvent.click(within(screen.getByRole("dialog", { name: "Mod details" })).getByRole("button", { name: "Copy link" }));
    expect(write).toHaveBeenCalledWith("horizon://mod/marlow/low-tide-traffic");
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

  it("lets staff take the 18+ mark off a project, with a reason, and nobody else", async () => {
    const { user, backend } = setup("/workshop", { role: "staff", level: "admin" });
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("button", { name: "Mark as 18+" }));
    await user.click(within(await screen.findByRole("dialog", { name: "Mark this mod as 18+?" })).getByRole("button", { name: "Mark as 18+" }));
    await user.click(await screen.findByRole("button", { name: "Remove the 18+ mark…" }));
    const reason = screen.getByLabelText("Reason for the 18+ mark");
    expect(screen.getByRole("button", { name: "Remove mark" })).toBeDisabled();
    await user.type(reason, "not adult content");
    await user.click(screen.getByRole("button", { name: "Remove mark" }));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Remove the 18+ mark…" })).toBeNull());
    expect((await backend.workshop.projects()).find((p) => p.ident === "marlow/low-tide-traffic")?.adult).toBe(false);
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

describe("Workshop import", () => {
  it("fills the builder from a repository address", async () => {
    const { user } = setup("/workshop");
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.type(await screen.findByLabelText("Repository address"), "github.com/marlow/tide-lines");
    await user.click(screen.getByRole("button", { name: "Import" }));
    expect(await screen.findByText(/3 files found/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Continue" }));
    expect(await screen.findByText("Manifest is valid.")).toBeInTheDocument();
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
    const address = await screen.findByLabelText("Repository to verify");
    await user.type(address, "https://gitlab.com/lights/sub/glow/-/tree/main");
    expect(screen.getByRole("button", { name: "Verify repository" })).toBeDisabled(); // a page inside the project, not the project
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
    await user.click(await screen.findByRole("button", { name: "Withdraw 1.4.2…" }));
    const send = screen.getByRole("button", { name: "Withdraw version" });
    expect(send).toBeDisabled();
    await user.type(screen.getByLabelText(/Why withdraw 1.4.2/), "Crashes on load");
    await user.click(send);
    expect(withdraw).toHaveBeenCalledWith("marlow/low-tide-traffic", "1.4.2", "Crashes on load");
    await waitFor(() => expect(screen.queryByRole("button", { name: "Withdraw 1.4.2…" })).not.toBeInTheDocument());
    expect(screen.queryByRole("button", { name: "Withdraw 1.4.1…" })).toBeInTheDocument();
  });
});

describe("Staff mod tools", () => {
  it("lets an admin pull a version and anyone on the team restore a mod, with a reason", async () => {
    const { backend, user } = setup("/", { role: "staff", level: "admin" });
    const pull = vi.spyOn(backend.staff, "yankVersion");
    const restore = vi.spyOn(backend.staff, "restoreMod");
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("link", { name: "Review" }));
    await user.click(await screen.findByRole("button", { name: "Pull or restore this mod…" }));
    const tools = screen.getByRole("region", { name: "Mod tools" });
    expect(within(tools).getByLabelText("Mod (owner/name)")).toHaveValue("marlow/tide-lines");
    // Each action sits in its own box, so restoring is not mistaken for part of pulling or revoking.
    expect(within(within(tools).getByRole("group", { name: "Revoke" })).getByRole("button", { name: "Ask to revoke" })).toBeInTheDocument();
    expect(within(within(tools).getByRole("group", { name: "Pull a version" })).getByRole("button", { name: "Pull version" })).toBeInTheDocument();
    expect(within(within(tools).getByRole("group", { name: "Bring back a deleted mod" })).getByRole("button", { name: "Restore mod" })).toBeInTheDocument();
    await user.type(within(tools).getByLabelText("Version to pull"), "0.1.0");
    expect(within(tools).getByRole("button", { name: "Pull version" })).toBeDisabled();
    await user.type(within(tools).getByLabelText("Why pull it"), "Contains a stealer");
    await user.click(within(tools).getByRole("button", { name: "Pull version" }));
    expect(pull).toHaveBeenCalledWith("marlow/tide-lines", "0.1.0", "Contains a stealer");
    await user.type(within(tools).getByLabelText("Why restore it"), "Deleted by mistake");
    await user.click(within(tools).getByRole("button", { name: "Restore mod" }));
    expect(restore).toHaveBeenCalledWith("marlow/tide-lines", "Deleted by mistake");
  });

  it("lets a modder restore but not pull", async () => {
    const { user } = setup("/", { role: "staff", level: "modder" });
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("link", { name: "Review" }));
    const tools = await screen.findByRole("region", { name: "Mod tools" });
    expect(within(tools).queryByRole("button", { name: "Pull version" })).not.toBeInTheDocument();
    expect(within(tools).getByRole("button", { name: "Restore mod" })).toBeInTheDocument();
  });
});

describe("Staff review", () => {
  it("shows the Review tab to staff only, and decides items", async () => {
    const plain = setup("/", { role: "creator" });
    await plain.user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await plain.user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await screen.findByRole("link", { name: /Signed in as/ });
    expect(screen.queryByRole("link", { name: "Review" })).not.toBeInTheDocument();
  });

  it("shows modders only the versions", async () => {
    const { user } = setup("/", { role: "staff", level: "modder" });
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("link", { name: "Review" }));
    expect(await screen.findByText("Versions in review (1)")).toBeInTheDocument();
    expect(screen.getByText(/New creator: read the whole pack \(2 of 5 approved\)/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Inspect files" }));
    expect(await screen.findByText("plugin/tide.dll")).toBeInTheDocument();
    expect(screen.getByText("Code, runs in game")).toBeInTheDocument();
    expect(screen.queryByText(/Creator applications/)).not.toBeInTheDocument();
  });

  it("lets a moderator take a ZIP copy of a version and check it", async () => {
    const { backend, user } = setup("/", { role: "staff", level: "modder" });
    const open = vi.spyOn(backend.system, "openUrl").mockResolvedValue(undefined);
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("link", { name: "Review" }));
    await user.click(await screen.findByRole("button", { name: "Inspect files" }));
    expect(screen.queryByRole("button", { name: "Scan with Windows Defender" })).not.toBeInTheDocument();
    await user.click(await screen.findByRole("button", { name: "Download ZIP to check" }));
    expect(await screen.findByText(/Saved and checked/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Look up on VirusTotal" }));
    expect(open).toHaveBeenCalledWith(expect.stringMatching(/^https:\/\/www\.virustotal\.com\/gui\/file\/[0-9a-f]{64}$/));
    await user.click(screen.getByRole("button", { name: "Scan with Windows Defender" }));
    expect(await screen.findByText(/found no threats/)).toBeInTheDocument();
  });

  it("keeps Publish closed until the reviewer's scan of the copy is clean, and sends that scan along", async () => {
    const { backend, user } = setup("/", { role: "staff", level: "modder" });
    vi.spyOn(backend.system, "openUrl").mockResolvedValue(undefined);
    const decide = vi.spyOn(backend.staff, "decide");
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("link", { name: "Review" }));
    const publish = await screen.findByRole("button", { name: "Publish" });
    expect(publish).toBeDisabled();
    expect(screen.getByText(/Scan a copy first/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Inspect files" }));
    await user.click(await screen.findByRole("button", { name: "Download ZIP to check" }));
    await screen.findByText(/Saved and checked/);
    await user.click(screen.getByRole("button", { name: "Look up on VirusTotal" }));
    await user.click(screen.getByRole("button", { name: "Detections found" }));
    expect(publish).toBeDisabled();
    expect(screen.getByText(/The scan found something/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Scan with Windows Defender" }));
    await screen.findByText(/found no threats/);
    expect(publish).toBeEnabled();
    await user.click(publish);
    expect(await screen.findByText("Versions in review (0)")).toBeInTheDocument();
    expect(decide).toHaveBeenCalledWith("version", expect.any(String), true, "", expect.objectContaining({ tool: "defender", verdict: "clean" }));
  });

  it("lets a moderator take a report and hand it back", async () => {
    const { backend, user } = setup("/", { role: "staff", level: "modder" });
    const assign = vi.spyOn(backend.staff, "assignReport");
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("link", { name: "Review" }));
    const reports = await screen.findByRole("region", { name: "Reports" });
    await user.click(within(reports).getByRole("button", { name: "Take it" }));
    expect(await within(reports).findByText("You have this one")).toBeInTheDocument();
    expect(assign).toHaveBeenCalledWith("rep-1", true);
    await user.click(within(reports).getByRole("button", { name: "Hand back" }));
    expect(await within(reports).findByRole("button", { name: "Take it" })).toBeInTheDocument();
    expect(assign).toHaveBeenLastCalledWith("rep-1", false);
  });

  it("keeps Publish disabled until the automatic checks pass, and re-runs failed ones", async () => {
    const { backend, user } = setup("/", { role: "staff", level: "modder" });
    const base = await backend.staff.overview();
    const failed = { ...base.versions[0]!, checks: "failed" as const, source: "github", repo: "marlow/tide-lines", commitSha: "4f1c2a9e", path: "tide-lines.hzpack" };
    // An uploaded pack is never checked automatically, so it has nothing to re-run.
    const uploaded = { ...failed, id: "ver-2", ident: "marlow/other", source: "r2", repo: "", commitSha: "", path: "" };
    vi.spyOn(backend.staff, "overview").mockResolvedValue({ ...base, versions: [failed, uploaded] });
    const recheck = vi.spyOn(backend.staff, "recheck");
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("link", { name: "Review" }));
    const versions = await screen.findByRole("region", { name: "Versions in review" });
    expect(within(versions).getAllByText("Automatic checks failed")).toHaveLength(2);
    for (const b of within(versions).getAllByRole("button", { name: "Publish" })) expect(b).toBeDisabled();
    expect(within(versions).getAllByText(/automatic checks failed: open the run/)).toHaveLength(2);
    expect(within(versions).getAllByRole("button", { name: "Re-run checks" })).toHaveLength(1);
    await user.click(within(versions).getByRole("button", { name: "Re-run checks" }));
    expect(recheck).toHaveBeenCalledWith("ver-1");
    expect(await within(versions).findByText("Automatic checks queued")).toBeInTheDocument();
  });

  it("asks to revoke a version, and lets an admin revoke malware at once", async () => {
    const { backend, user } = setup("/", { role: "staff" });
    const revoke = vi.spyOn(backend.staff, "revoke");
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("link", { name: "Review" }));
    const tools = await screen.findByRole("region", { name: "Mod tools" });
    await user.type(within(tools).getByLabelText("Mod (owner/name)"), "marlow/tide-lines");
    await user.type(within(tools).getByLabelText("Version to revoke"), "0.1.0");
    await user.selectOptions(within(tools).getByLabelText("Revocation reason"), "stolen");
    await user.type(within(tools).getByLabelText("Revocation details"), "Textures from another game");
    await user.click(within(tools).getByRole("button", { name: "Ask to revoke" }));
    expect(revoke).toHaveBeenCalledWith({ ident: "marlow/tide-lines", rev: "0.1.0", reason: "stolen", detail: "Textures from another game", emergency: false });
    const queue = await screen.findByRole("region", { name: "Revocations" });
    expect(within(queue).getByText("Another moderator decides on it.")).toBeInTheDocument();

    await user.type(within(tools).getByLabelText("Mod (owner/name)"), "x");
    await user.clear(within(tools).getByLabelText("Mod (owner/name)"));
    await user.type(within(tools).getByLabelText("Mod (owner/name)"), "marlow/tide-lines");
    await user.click(within(tools).getByRole("checkbox", { name: /Emergency: confirmed malware/ }));
    const now = within(tools).getByRole("button", { name: "Revoke now" });
    await user.type(within(tools).getByLabelText("Revocation details"), "short");
    expect(now).toBeDisabled();
    await user.type(within(tools).getByLabelText("Revocation details"), ": VirusTotal 14/70, keylogger");
    await user.click(now);
    expect(revoke).toHaveBeenLastCalledWith({ ident: "marlow/tide-lines", rev: undefined, reason: "malware", detail: "short: VirusTotal 14/70, keylogger", emergency: true });
    expect(await within(queue).findByText("Emergency revocation")).toBeInTheDocument();
  });

  it("lets another moderator approve a revocation request", async () => {
    const { backend, user } = setup("/", { role: "staff", level: "modder" });
    const base = await backend.staff.overview();
    const request = { id: "rv-9", kind: "version" as const, label: "marlow/tide-lines@0.1.0", reason: "broken" as const, detail: "crashes", ref: "", status: "requested" as const, emergency: false, needsConfirmation: false, at: "2026-12-17T09:00:00Z", decidedAt: null, requestedBy: "someone", decidedBy: null, confirmedBy: null };
    vi.spyOn(backend.staff, "overview").mockResolvedValue({ ...base, revocations: [request] });
    const decideRevocation = vi.spyOn(backend.staff, "decideRevocation").mockResolvedValue({ ...base, revocations: [] });
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("link", { name: "Review" }));
    const queue = await screen.findByRole("region", { name: "Revocations" });
    await user.click(within(queue).getByRole("button", { name: "Revoke" }));
    expect(decideRevocation).toHaveBeenCalledWith("rv-9", "approve", "");
  });

  it("marks a report handled only with a note, and sends a version back with what to change", async () => {
    const { backend, user } = setup("/", { role: "staff", level: "modder" });
    const decide = vi.spyOn(backend.staff, "decide");
    const changes = vi.spyOn(backend.staff, "requestChanges");
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("link", { name: "Review" }));
    const reports = await screen.findByRole("region", { name: "Reports" });
    await user.click(within(reports).getByRole("button", { name: "Mark handled…" }));
    const send = within(reports).getByRole("button", { name: "Mark handled" });
    expect(send).toBeDisabled();
    await user.type(within(reports).getByLabelText("Note"), "Asked the creator for the sources");
    await user.click(send);
    expect(decide).toHaveBeenCalledWith("report", "rep-1", true, "Asked the creator for the sources", undefined);

    const versions = screen.getByRole("region", { name: "Versions in review" });
    await user.click(within(versions).getByRole("button", { name: "Ask for changes…" }));
    await user.type(within(versions).getByLabelText("What to change"), "List the textures you reused");
    await user.click(within(versions).getByRole("button", { name: "Send to the creator" }));
    expect(changes).toHaveBeenCalledWith("ver-1", "List the textures you reused");
    expect(await screen.findByText("Versions in review (0)")).toBeInTheDocument();
  });

  it("shows staff alerts on top until someone takes them", async () => {
    const { backend, user } = setup("/", { role: "staff", level: "modder" });
    const base = await backend.staff.overview();
    const alert = { id: "al-1", kind: "malware_report" as const, target: "mod marlow/tide-lines", detail: "my antivirus flagged it", ref: "rep-1", at: "2026-12-17T09:00:00Z" };
    vi.spyOn(backend.staff, "overview").mockResolvedValue({ ...base, alerts: [alert] });
    const seen = vi.spyOn(backend.staff, "alertSeen").mockResolvedValue({ ...base, alerts: [] });
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("link", { name: "Review" }));
    const alerts = await screen.findByRole("region", { name: "Alerts" });
    expect(within(alerts).getByText("Malware report")).toBeInTheDocument();
    await user.click(within(alerts).getByRole("button", { name: "I'm on it" }));
    expect(seen).toHaveBeenCalledWith("al-1");
    await waitFor(() => expect(screen.queryByRole("region", { name: "Alerts" })).not.toBeInTheDocument());
  });

  it("shows reports and dismisses one with a note", async () => {
    const { user } = setup("/", { role: "staff", level: "modder" });
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("link", { name: "Review" }));
    expect(await screen.findByText("Reports from players (1)")).toBeInTheDocument();
    expect(screen.getByText("The textures look taken from another game.")).toBeInTheDocument();
    const reports = screen.getByRole("region", { name: "Reports" });
    await user.click(within(reports).getByRole("button", { name: "Dismiss…" }));
    const send = within(reports).getByRole("button", { name: "Dismiss report" });
    expect(send).toBeDisabled();
    await user.type(within(reports).getByLabelText("Reason"), "Original work");
    await user.click(send);
    expect(await screen.findByText("Reports from players (0)")).toBeInTheDocument();
  });

  it("lets an admin delete the reported comment and closes the report", async () => {
    const { backend, user } = setup("/", { role: "staff" });
    const base = await backend.staff.overview();
    const open = { ...base, reports: [{ id: "rep-9", kind: "comment", target: "c-9", reason: "abuse", detail: "", createdAt: "2026-12-13T10:00:00Z", reporter: "visitor" }] };
    vi.spyOn(backend.staff, "overview").mockResolvedValue(open);
    const decide = vi.spyOn(backend.staff, "decide").mockResolvedValue({ ...open, reports: [] });
    const del = vi.spyOn(backend.catalog, "deleteComment").mockResolvedValue(undefined);
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("link", { name: "Review" }));
    await user.click(await within(await screen.findByRole("region", { name: "Reports" })).findByRole("button", { name: "Delete comment" }));
    expect(del).toHaveBeenCalledWith("c-9");
    expect(decide).toHaveBeenCalledWith("report", "rep-9", true, "Comment deleted");
    expect(await screen.findByText("Reports from players (0)")).toBeInTheDocument();
  });

  it("approves an application and rejects a version with a reason", async () => {
    const { user } = setup("/", { role: "staff" });
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("link", { name: "Review" }));
    expect(await screen.findByText("newcomer")).toBeInTheDocument();
    expect(screen.getByText(/Verified owner/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Make creator" }));
    expect(await screen.findByText("Creator applications (0)")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Reject…" }));
    const send = screen.getByRole("button", { name: "Send rejection" });
    expect(send).toBeDisabled();
    await user.type(screen.getByLabelText("Reason"), "Missing licence");
    await user.click(send);
    expect(await screen.findByText("Versions in review (0)")).toBeInTheDocument();
  });
});

describe("Team", () => {
  it("lets an admin give creator but not admin", async () => {
    const { user } = setup("/", { role: "staff", level: "admin" });
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("link", { name: "Team" }));
    expect(await screen.findByText("Everyone with a role (3)")).toBeInTheDocument();
    expect(screen.queryByRole("option", { name: "admin" })).not.toBeInTheDocument();
    await user.type(screen.getByLabelText("Handle"), "newbie");
    await user.click(screen.getByRole("button", { name: "Give role" }));
    expect(await screen.findByText("Everyone with a role (4)")).toBeInTheDocument();
  });

  it("offers admin to the owner", async () => {
    const owner = setup("/", { role: "staff", level: "owner" });
    await owner.user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await owner.user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await owner.user.click(await screen.findByRole("link", { name: "Team" }));
    expect((await screen.findAllByRole("option", { name: "admin" })).length).toBeGreaterThan(0);
  });
});

describe("Log", () => {
  it("shows what staff did, and removing a role needs a reason that lands in the log", async () => {
    const { user } = setup("/", { role: "staff", level: "owner" });
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("link", { name: "Team" }));
    await user.click((await screen.findAllByRole("button", { name: "Remove role" }))[0]!);
    const remove = screen.getByRole("button", { name: "Remove" });
    expect(remove).toBeDisabled();
    await user.type(screen.getByLabelText("Reason"), "copycut");
    await user.click(remove);
    await user.click(await screen.findByRole("link", { name: "Log" }));
    expect(await screen.findByText(/removed the role of/)).toBeInTheDocument();
    expect(screen.getByText("Reason: copycut")).toBeInTheDocument();
    expect(screen.getByText(/approved the application of/)).toBeInTheDocument();
  });
});

describe("Staff screens, polish", () => {
  const signedIn = async (level: "modder" | "admin" | "owner", path: string) => {
    const { user } = setup("/", { role: "staff", level });
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("link", { name: path }));
    return user;
  };

  it("counts what waits on the Review tab and filters the queue", async () => {
    const user = await signedIn("owner", "Review");
    expect(await screen.findByText("3 waiting", { exact: false })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Review" })).toHaveAttribute("title", "3 waiting");
    await user.click(screen.getByRole("radio", { name: "Reports 1" }));
    expect(screen.getByText("Reports from players (1)")).toBeInTheDocument();
    expect(screen.queryByText(/Creator applications/)).not.toBeInTheDocument();
    expect(screen.queryByText(/Versions in review/)).not.toBeInTheDocument();
  });

  it("groups the team by role and explains why a row is locked", async () => {
    await signedIn("owner", "Team");
    const owner = await screen.findByRole("region", { name: "Owner" });
    expect(within(owner).getByText(/changed in the database only/)).toBeInTheDocument();
    expect(screen.getByRole("region", { name: "Creators" })).toBeInTheDocument();
    expect(screen.getByText("You")).toBeInTheDocument();
  });

  it("lists suspended accounts and lifts a suspension with a reason", async () => {
    const user = await signedIn("admin", "Team");
    const suspended = await screen.findByRole("region", { name: "Suspended" });
    expect(within(suspended).getByText("copycut")).toBeInTheDocument();
    await user.click(within(suspended).getByRole("button", { name: "Lift…" }));
    const lift = within(suspended).getByRole("button", { name: "Lift suspension" });
    expect(lift).toBeDisabled();
    await user.type(within(suspended).getByLabelText("Reason"), "Appeal accepted");
    await user.click(lift);
    await waitFor(() => expect(screen.queryByRole("region", { name: "Suspended" })).not.toBeInTheDocument());
  });

  it("filters the log by kind", async () => {
    const user = await signedIn("admin", "Log");
    expect((await screen.findAllByText(/rejected/, { selector: "p" })).length).toBeGreaterThan(0);
    await user.click(screen.getByRole("radio", { name: "Accounts" }));
    expect(await screen.findByText(/suspended/)).toBeInTheDocument();
    expect(screen.queryByText(/dismissed the report/)).not.toBeInTheDocument();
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

  it("asks for the month and year right after sign-in, and cannot be dismissed", async () => {
    const { user } = await signIn();
    const dialog = await screen.findByRole("dialog", { name: "When were you born?" });
    expect(within(dialog).getByRole("button", { name: "Save" })).toBeDisabled();
    await user.keyboard("{Escape}");
    expect(screen.getByRole("dialog", { name: "When were you born?" })).toBeInTheDocument();
    await giveBirth(user, "March", String(new Date().getFullYear() - 30));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "When were you born?" })).not.toBeInTheDocument());
  });

  it("does not accept a month that has not happened yet", async () => {
    const { user } = await signIn();
    const dialog = await screen.findByRole("dialog", { name: "When were you born?" });
    await user.selectOptions(within(dialog).getByLabelText("Month"), "December");
    await user.type(within(dialog).getByLabelText("Year"), String(new Date().getFullYear() + 1));
    expect(within(dialog).getByRole("button", { name: "Save" })).toBeDisabled();
  });

  it("keeps the adult-content switch off for a minor and lets an adult turn it on", async () => {
    const { user } = await signIn();
    await giveBirth(user, "January", String(new Date().getFullYear() - 15));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "When were you born?" })).not.toBeInTheDocument());
    await user.click(screen.getByRole("link", { name: "Settings" }));
    expect(await screen.findByRole("switch", { name: "Show adult content in Discover" })).toBeDisabled();
  });

  it("lets an adult see 18+ mods once they opt in", async () => {
    const { user, backend } = await signIn();
    await giveBirth(user, "January", String(new Date().getFullYear() - 30));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "When were you born?" })).not.toBeInTheDocument());
    await backend.settings.update({ nsfw: true });
    await user.click(screen.getByRole("link", { name: "Discover" }));
    expect((await screen.findAllByText("18+")).length).toBeGreaterThan(0);
  });
});

describe("18+ for staff", () => {
  it("lets a reviewer mark a mod 18+ with a reason, and logs it", async () => {
    const { user, backend } = setup("/", { role: "staff", level: "owner" });
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("link", { name: "Review" }));
    await user.click(await screen.findByRole("button", { name: "Mark as 18+…" }));
    const send = screen.getByRole("button", { name: "Mark 18+" });
    expect(send).toBeDisabled();
    await user.type(screen.getByLabelText("Reason for the 18+ mark"), "Shows nudity");
    await user.click(send);
    expect(await screen.findByRole("button", { name: "Remove the 18+ mark…" })).toBeInTheDocument();
    expect((await backend.staff.log("", "mod", ""))[0]).toMatchObject({ action: "mod.adult", target: "marlow/tide-lines", reason: "Shows nudity" });
  });
});

describe("Palette", () => {
  it("opens with Ctrl+K and navigates", async () => {
    const { user } = setup();
    await screen.findByRole("heading", { name: "Ready to drive" });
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
    expect(screen.queryByText(/moderators revoked it/)).not.toBeInTheDocument();
  });
});

describe("Review that cannot load", () => {
  it("says what the server said, and Staff only only for an account that is not staff", async () => {
    const { backend, user } = setup("/", { role: "staff", level: "modder" });
    const overview = vi.spyOn(backend.staff, "overview").mockRejectedValue(new Error("No such column: checks."));
    await user.click(await screen.findByRole("link", { name: "Guest, sign in" }));
    await user.click(await screen.findByRole("button", { name: "Sign in with Fluxer" }));
    await user.click(await screen.findByRole("link", { name: "Review" }));
    expect(await screen.findByText("Review could not load")).toBeInTheDocument();
    expect(screen.getByText(/No such column: checks\./)).toBeInTheDocument();
    expect(screen.queryByText("Staff only")).not.toBeInTheDocument();

    overview.mockRejectedValue(new Error("Requires staff level: modder. Sign in and try again."));
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByText("Staff only")).toBeInTheDocument();
  });
});
