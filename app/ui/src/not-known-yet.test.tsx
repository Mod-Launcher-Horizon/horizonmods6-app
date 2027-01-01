import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { beforeEach, expect, it } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

beforeEach(() => { localStorage.setItem("hz.tour", "1"); localStorage.setItem("hz.tour.workshop", "1"); });
const open = async (path: string, prepare: (b: MockBackend) => void) => {
  const backend = new MockBackend({ simulate: false });
  await backend.account.signIn();
  prepare(backend);
  render(<MemoryRouter initialEntries={[path]}><App backend={backend} /></MemoryRouter>);
};

it("the Workshop does not offer a first project while it asks for the ones there are", async () => {
  let answer!: () => void;
  await open("/workshop", (b) => { const real = b.workshop.projects.bind(b.workshop); const wait = new Promise<void>((r) => { answer = r; }); b.workshop.projects = () => wait.then(real); });
  expect(await screen.findByRole("status", { name: "Loading your mods" })).toBeInTheDocument();
  await act(async () => { await new Promise((r) => setTimeout(r, 200)); });
  expect(screen.queryByText("Start your first project")).toBeNull();
  await act(async () => answer());
  expect(await screen.findByRole("complementary", { name: "Projects" })).toBeInTheDocument();
  expect(screen.queryByRole("status", { name: "Loading your mods" })).toBeNull();
});

it("the Workshop still offers the first project to someone who has none", async () => {
  await open("/workshop", (b) => { b.workshop.projects = async () => []; });
  expect(await screen.findByText("Start your first project")).toBeInTheDocument();
});

it("a rating that could not be read is not called missing, and can be asked for again", async () => {
  let down = true;
  await open("/discover?mod=nova-ridge/gulf-coast-dusk", (b) => { const real = b.catalog.rating.bind(b.catalog); b.catalog.rating = async (i) => { if (down) throw new Error("The server did not answer."); return real(i); }; });
  const words = await screen.findByText(/Could not load the rating/);
  expect(screen.queryByText("Not rated yet")).toBeNull();
  down = false;
  fireEvent.click(words.querySelector("button")!);
  await waitFor(() => expect(screen.queryByText(/Could not load the rating/)).toBeNull());
  expect(screen.getByText(/^from \d+ players?$/)).toBeInTheDocument();
});

it("screenshots that could not be read are not called missing", async () => {
  await open("/workshop", (b) => { b.workshop.gallery = async () => { throw new Error("The server did not answer."); }; });
  await screen.findByRole("complementary", { name: "Projects" });
  fireEvent.click(document.getElementById("ws-tab-text")!);
  expect(await screen.findByText(/Could not read which screenshots you sent/)).toBeInTheDocument();
  expect(screen.queryByText("None yet.")).toBeNull();
});
