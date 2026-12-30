import { MemoryRouter } from "react-router";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { CreatorStats, type OwnMod } from "./components/CreatorStats";
import type { ModStats } from "./ipc/contract";
import { MockBackend } from "./ipc/mock";
import { createAppStore, StoreContext } from "./state/store";

const day = (i: number) => new Date(Date.UTC(2026, 6, 1 + i)).toISOString().slice(0, 10);
/** 180 full days ending 27 Dec, then today; `counts` is by index, 179 being the last full day. */
const numbers = (counts: Record<number, number>, released = day(0)): ModStats => ({
  days: Array.from({ length: 181 }, (_, i) => ({ day: day(i), count: counts[i] ?? 0 })),
  downloads: 57, followers: 1, newFollowers: { d30: 1, d90: 1 }, versions: [{ rev: "1.1.0", channel: "beta", status: "published", downloads: 7, publishedAt: released }],
  rating: { average: null, count: 0, stars: [0, 0, 0, 0, 0], recent: { d30: 0, d90: 0 } },
});

const show = (stats: () => Promise<ModStats>, others?: OwnMod[]) => {
  const backend = new MockBackend({ simulate: false });
  backend.workshop.stats = stats;
  return render(<MemoryRouter><StoreContext.Provider value={{ store: createAppStore(backend), backend }}><CreatorStats ident="marlow/x" {...(others ? { others } : {})} /></StoreContext.Provider></MemoryRouter>);
};

describe("creator statistics", () => {
  it("says what changed, with totals, a labelled chart and a table of the same days, for either period", async () => {
    show(async () => numbers({ 100: 40, 140: 10, 179: 24, 180: 999 })); // today is not over: left out
    expect(await screen.findByText("Downloads are up: 24 in the last 30 days, 10 in the 30 before. Today so far: 999 downloads.")).toBeInTheDocument();
    expect(screen.getByRole("group", { name: "Downloads, last 30 days" })).toHaveTextContent("14 more than the 30 days before (+140%)");
    expect(screen.getByRole("img", { name: "Downloads per day. 24 downloads in the last 30 days, at most 24 on 27 Dec. Today so far: 999 downloads." })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Last 90 days" }));
    // nothing in the 90 days before: said as a number, without a percentage of nothing
    expect(screen.getByRole("group", { name: "Downloads, last 90 days" })).toHaveTextContent("74 more than the 90 days before");
    expect(screen.getByRole("img", { name: "Downloads per day. 74 downloads in the last 90 days, at most 40 on 9 Oct. Today so far: 999 downloads." })).toBeInTheDocument();
    await userEvent.click(screen.getByText("Daily numbers as a table"));
    expect(screen.getByRole("row", { name: "9 Oct 40" })).toBeInTheDocument();
    expect(screen.getByRole("table", { name: "Downloads per version, all time" })).toHaveTextContent("1.1.0 beta7");
    expect(screen.queryByRole("table", { name: "Ratings" })).toBeNull();
    expect(screen.queryByRole("table", { name: "Your mods, all time" })).toBeNull();
  });

  it("compares nothing with a time before the mod was out, marks the release, and compares the creator's mods", async () => {
    show(async () => numbers({ 179: 24 }, `${day(170)}T10:00:00Z`), [{ ident: "marlow/x", title: "X", downloads: 0 }, { ident: "marlow/y", title: "Y", downloads: 300 }]);
    expect(await screen.findByText("1.1.0 came out on 18 Dec.")).toBeInTheDocument();
    expect(screen.getByRole("group", { name: "Downloads, last 30 days" })).toHaveTextContent("Nothing to compare with yet");
    expect(screen.getByText("Releases: 1.1.0 on 18 Dec")).toBeInTheDocument();
    const mods = within(screen.getByRole("table", { name: "Your mods, all time" })).getAllByRole("row").slice(1);
    expect(mods.map((r) => r.textContent)).toEqual(["Y300", "X (this mod)57"]);
  });

  it("draws nothing for a mod nobody has touched yet", async () => {
    show(async () => ({ ...numbers({}), downloads: 0, followers: 0, newFollowers: { d30: 0, d90: 0 } }));
    expect(await screen.findByText("Nothing to count yet")).toBeInTheDocument();
    expect(screen.queryByRole("img")).toBeNull();
  });

  it("says when the numbers could not be read, and tries again", async () => {
    let fail = true;
    show(async () => { if (fail) throw new Error("no"); return numbers({ 0: 3 }); });
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not load the statistics.");
    fail = false;
    await userEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByText("No downloads in the last 30 days.")).toBeInTheDocument();
  });
});

describe("release day", () => {
  it("shows today's downloads apart, marked as not over", async () => {
    show(async () => numbers({ 180: 57 }, `${day(180)}T08:00:00Z`));
    expect(await screen.findByText("1.1.0 came out today. Today so far: 57 downloads.")).toBeInTheDocument();
    expect(screen.getByRole("group", { name: "Downloads, last 30 days" })).toHaveTextContent("57 more today so far");
    expect(screen.getByRole("img", { name: "Downloads per day. No downloads in the last 30 full days. Today so far: 57 downloads." })).toBeInTheDocument();
    expect(document.querySelectorAll(".cs-today .cs-bar")).toHaveLength(1);
  });

  it("says nothing of a faded bar or a peak when there is nothing to draw", async () => {
    show(async () => numbers({}, `${day(180)}T08:00:00Z`));
    expect(await screen.findByText("1.1.0 came out today.")).toBeInTheDocument();
    expect(screen.queryByText("The faded bar at the end is today so far.")).toBeNull();
    expect(document.querySelector(".cs-peak")).toBeNull();
  });
});
