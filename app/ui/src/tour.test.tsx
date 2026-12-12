import { fireEvent, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router";
import { describe, expect, it, vi } from "vitest";
import { Tour, WORKSHOP_STEPS } from "./components/Tour";

describe("Tour", () => {
  it("steps forward and back, and closes on Esc or Done", () => {
    const onClose = vi.fn();
    render(<MemoryRouter><Tour onClose={onClose} /></MemoryRouter>);
    expect(screen.getByText("Welcome to HorizonMods")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.getByText("Your game")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Back" }));
    expect(screen.getByText("Welcome to HorizonMods")).toBeInTheDocument();
    fireEvent.keyDown(window, { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(1);
  });
  it("reaches the last step and offers Done", () => {
    const onClose = vi.fn();
    render(<MemoryRouter><Tour onClose={onClose} /></MemoryRouter>);
    for (let n = 0; n < 8; n++) fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.getByText("STEP 9 OF 9")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    expect(onClose).toHaveBeenCalledTimes(1);
  });
  it("runs the Workshop tutorial to its last step", () => {
    render(<MemoryRouter><Tour steps={WORKSHOP_STEPS} onClose={vi.fn()} /></MemoryRouter>);
    expect(screen.getByText("Welcome to the Workshop")).toBeInTheDocument();
    for (let n = 1; n < WORKSHOP_STEPS.length; n++) fireEvent.click(screen.getByRole("button", { name: "Next" }));
    expect(screen.getByText(`STEP ${WORKSHOP_STEPS.length} OF ${WORKSHOP_STEPS.length}`)).toBeInTheDocument();
  });
});
