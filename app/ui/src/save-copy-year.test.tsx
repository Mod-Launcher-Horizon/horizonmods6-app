import { MemoryRouter } from "react-router";
import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import { SavesSetting } from "./components/SavesSetting";
import { MockBackend } from "./ipc/mock";
import { StoreContext, createAppStore } from "./state/store";

it("a save copy from another year names the year, one from this year does not", async () => {
  const backend = new MockBackend({ simulate: false });
  const y = new Date().getFullYear();
  const at = (year: number) => new Date(year, 0, 5, 12).getTime() / 1000;
  const copy = { label: "Before a launch", files: 2, bytes: 10 };
  backend.saves.get = async () => ({ dir: "C:/saves", keep: 5, bytes: 10, snapshots: [{ id: "a", at: at(y), ...copy }, { id: "b", at: at(y - 1), ...copy }] });
  render(<MemoryRouter><StoreContext.Provider value={{ store: createAppStore(backend), backend }}><SavesSetting /></StoreContext.Provider></MemoryRouter>);
  const [now, before] = await screen.findAllByRole("button", { name: /^Put back the copy from/ });
  expect(now).not.toHaveAccessibleName(new RegExp(String(y)));
  expect(before).toHaveAccessibleName(new RegExp(`Jan 5, ${y - 1}`));
});
