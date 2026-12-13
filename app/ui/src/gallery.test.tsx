import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { Carousel } from "./components/Gallery";
import { MockBackend } from "./ipc/mock";

describe("screenshots", () => {
  it("go to review when a creator sends them and leave it when decided", async () => {
    const b = new MockBackend({ simulate: false, role: "staff", level: "admin" });
    expect(await b.staff.galleries()).toHaveLength(0);
    await b.workshop.setGallery("marlow/tide-lines", ["shots/a.png", "shots/b.png"]);
    const [g] = await b.staff.galleries();
    expect(g?.images.map((i) => i.path)).toEqual(["shots/a.png", "shots/b.png"]);
    await b.staff.decideGallery("marlow/tide-lines", "approve", "");
    expect(await b.staff.galleries()).toHaveLength(0);
  });

  it("shows one picture at a time and steps through them", async () => {
    render(<Carousel sources={["data:image/png;base64,AA", "data:image/png;base64,BB"]} />);
    expect(screen.getByRole("img").getAttribute("src")).toContain("AA");
    await userEvent.click(screen.getByRole("button", { name: "Next screenshot" }));
    expect(screen.getByRole("img").getAttribute("src")).toContain("BB");
    expect(screen.getByText("2 / 2")).toBeTruthy();
  });
});
