import { MemoryRouter } from "react-router";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { Feedback, ReportModal } from "./components/Feedback";
import type { ModComment } from "./ipc/contract";
import { MockBackend } from "./ipc/mock";
import { StoreContext, createAppStore } from "./state/store";

const ident = "rook-garage/salt-and-chrome";
const written = (body: string, bug = false): ModComment => ({ id: `new-${body}`, author: "marlow", body, createdAt: "2026-12-14T10:00:00.000Z", editedAt: null, likes: 0, liked: false, mentions: [], replies: [], bug }) as never;

async function shown(what = (part: "comments" | "bugs") => <Feedback ident={ident} part={part} />, backend = new MockBackend({ simulate: false })) {
  const store = createAppStore(backend);
  await backend.account.signIn();
  store.setState({ account: await backend.account.get() });
  const page = (part: "comments" | "bugs") => <MemoryRouter><StoreContext.Provider value={{ store, backend }}>{what(part)}</StoreContext.Provider></MemoryRouter>;
  /** The server answers only when `answer` is called. */
  let answer!: () => void;
  const add = vi.fn((_i: string, body: string, _p?: string, bug?: boolean) => new Promise<ModComment>((done) => { answer = () => done(written(body, bug)); }));
  backend.catalog.addComment = add as never;
  return { backend, add, answer: () => answer(), page, ...render(page("comments")) };
}
const box = () => screen.findByLabelText<HTMLTextAreaElement>("Write a comment");

describe("sending a comment", () => {
  it("happens once, and keeps what is typed while it is on its way", async () => {
    const { add, answer } = await shown();
    await userEvent.type(await box(), "First words");
    fireEvent.keyDown(await box(), { key: "Enter", ctrlKey: true });
    fireEvent.keyDown(await box(), { key: "Enter", ctrlKey: true });
    expect(screen.getByRole("button", { name: "Post" })).toBeDisabled();
    await userEvent.type(await box(), " and more");
    answer();
    expect(await screen.findByText("First words")).toBeInTheDocument();
    expect(add).toHaveBeenCalledTimes(1);
    expect(await box()).toHaveValue("First words and more");
  });

  it("does not put it among the bug reports opened meanwhile", async () => {
    const { answer, page, rerender } = await shown();
    await userEvent.type(await box(), "Only a comment");
    await userEvent.click(screen.getByRole("button", { name: "Post" }));
    rerender(page("bugs"));
    await screen.findByLabelText("Report a bug");
    answer();
    await waitFor(() => expect(screen.getByRole("button", { name: "Send report" })).toBeInTheDocument());
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.queryByText("Only a comment")).toBeNull();
    rerender(page("comments"));
    expect(await box()).toHaveValue("");
  });

  it("text that was not sent is back when the mod page is opened again", async () => {
    const one = await shown();
    await userEvent.type(await box(), "Half a thought");
    one.unmount();
    await shown(undefined, one.backend);
    expect(await box()).toHaveValue("Half a thought");
  });
});

it("a comment sent while the mod page closes does not come back as unsent", async () => {
  const one = await shown();
  await userEvent.type(await box(), "On my way out");
  await userEvent.click(screen.getByRole("button", { name: "Post" }));
  one.unmount();
  one.answer();
  await new Promise((r) => setTimeout(r, 20));
  await shown(undefined, one.backend);
  expect(await box()).toHaveValue("");
});

it("a report to the moderators is sent once", async () => {
  const { backend } = await shown(() => <ReportModal kind="mod" id={ident} title="Report this mod" about={ident} onClose={() => undefined} />);
  const report = vi.fn(() => new Promise<void>(() => undefined));
  backend.catalog.report = report as never;
  await userEvent.dblClick(screen.getByRole("button", { name: "Send report" }));
  expect(report).toHaveBeenCalledTimes(1);
});
