import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { beforeEach, expect, it } from "vitest";
import { App } from "./App";
import { MockBackend } from "./ipc/mock";

beforeEach(() => { localStorage.clear(); localStorage.setItem("hz.tour", "1"); localStorage.setItem("hz.tour.workshop", "1"); });
const PATH = /[A-Z]:[\\/]/;
/** Everything that can be read on the page: words, and fields whose text is not masked. */
const readable = () => [document.body.textContent ?? "", ...[...document.querySelectorAll<HTMLInputElement>("input:not([type=password])")].map((i) => i.value), ...[...document.querySelectorAll("[title]")].map((e) => e.getAttribute("title")!)].join("\n");
const open = async (path: string, streamerMode: boolean, member = false) => {
  const backend = new MockBackend({ simulate: false });
  if (member) await backend.account.signIn();
  await backend.settings.update({ streamerMode });
  backend.ports.installed = async () => [];
  backend.ports.detect = async () => "D:/Users/someone/Games/Port";
  // a build that needs a port, and none chosen yet: then Home offers the one it found
  const status = await backend.game.status();
  if (path === "/") backend.game.status = async () => ({ ...status, installs: status.installs.map((i) => ({ ...i, consoleBuild: true })) });
  else backend.launcher.get = async () => ({ exe: "D:/Users/someone/Tools/start.exe", args: "--data D:/Users/someone", standalone: false });
  render(<MemoryRouter initialEntries={[path]}><App backend={backend} /></MemoryRouter>);
};

it.each([[false], [true]])("Settings: the paths of a port and of the launcher (streamer mode %s)", async (streamer) => {
  await open("/settings", streamer);
  await screen.findAllByText(/Found your own copy/);
  await waitFor(() => expect(screen.getByLabelText("Launcher program")).toHaveValue("D:/Users/someone/Tools/start.exe"));
  await screen.findByText(/You have set your own launcher/);
  expect(PATH.test(readable())).toBe(!streamer);
  expect(readable().includes("start.exe")).toBe(!streamer);
});

it.each([[false], [true]])("Home: the path of a port that was found (streamer mode %s)", async (streamer) => {
  await open("/", streamer);
  await screen.findByRole("region", { name: "Port found" });
  expect(PATH.test(readable())).toBe(!streamer);
});

it.each([[false], [true]])("Workshop: the folder of a mod (streamer mode %s)", async (streamer) => {
  await open("/workshop", streamer, true);
  fireEvent.click(await screen.findByRole("button", { name: "Choose folder" }));
  await screen.findByText(streamer ? "hidden in streamer mode" : "C:/Projects/tide-lines");
  expect(PATH.test(readable())).toBe(!streamer);
});
