import { MemoryRouter } from "react-router";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { comparisons } from "./components/Compare";
import { Feedback } from "./components/Feedback";
import { Markdown } from "./components/Markdown";
import { MockBackend } from "./ipc/mock";
import { createAppStore, StoreContext } from "./state/store";

const shell = (backend: MockBackend, child: React.ReactNode) => {
  const store = createAppStore(backend);
  store.setState({ account: { kind: "member", handle: "marlow" } as never });
  return <MemoryRouter><StoreContext.Provider value={{ store, backend }}>{child}</StoreContext.Provider></MemoryRouter>;
};

describe("creator tools", () => {
  it("keeps bug reports apart from comments and lets the creator mark them fixed", async () => {
    const backend = new MockBackend({ simulate: false });
    (backend as unknown as { acct: unknown }).acct = { kind: "member", handle: "marlow" };
    await backend.catalog.addComment("marlow/low-tide-traffic", "It crashes", undefined, true);
    render(shell(backend, <Feedback ident="marlow/low-tide-traffic" />));
    await userEvent.click(await screen.findByRole("button", { name: "Bug reports" }));
    expect(await screen.findByText("It crashes")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: /^Mark as fixed/ }));
    expect(await screen.findByText("Fixed")).toBeInTheDocument();
  });

  it("draws a video only for a YouTube address on its own, and pairs marked pictures", () => {
    const { container } = render(shell(new MockBackend({ simulate: false }), <Markdown text={"https://youtu.be/dQw4w9WgXcQ\n\nhttps://youtu.be.evil.example/dQw4w9WgXcQ"} />));
    expect(container.querySelectorAll(".md-video")).toHaveLength(1);
    expect(comparisons(["a#before=0", "c#after=0"])).toHaveLength(1);
  });
});
