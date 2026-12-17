import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { CheckFile, cleanHash } from "./components/CheckFile";
import { MockBackend } from "./ipc/mock";
import { StoreContext, createAppStore } from "./state/store";

const SUM = "0123456789abcdef".repeat(4);

function shown() {
  const backend = new MockBackend({ simulate: false });
  render(<StoreContext.Provider value={{ store: createAppStore(backend), backend }}><CheckFile onClose={() => {}} /></StoreContext.Provider>);
  return userEvent.setup();
}

describe("check a file", () => {
  it("reads the author's hash however it was written", () => {
    expect(cleanHash(`  SHA-256: ${SUM.toUpperCase()} \n`)).toBe(SUM);
    expect(cleanHash(`sha256 ${SUM.slice(0, 32)} ${SUM.slice(32)}`)).toBe(SUM);
  });

  it("shows the file's hash and says whether it matches the one the author published", async () => {
    const user = shown();
    await user.click(screen.getByRole("button", { name: "Choose a file" }));
    expect(await screen.findByText(SUM)).toBeInTheDocument();
    const box = screen.getByLabelText("Hash from the author");
    await user.type(box, SUM.toUpperCase());
    expect(await screen.findByText(/Match\. This is the file the author published/)).toBeInTheDocument();
    await user.clear(box);
    await user.type(box, "f".repeat(64));
    expect(await screen.findByRole("alert")).toHaveTextContent("No match");
    await user.clear(box);
    await user.type(box, "abc");
    expect(await screen.findByRole("alert")).toHaveTextContent("64 letters and digits");
  });
});
