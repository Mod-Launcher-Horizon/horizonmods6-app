import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach, beforeEach } from "vitest";

// the first-run tour is a modal; tests opt in to it explicitly
beforeEach(() => globalThis.localStorage?.setItem("hz.tour", "1"));
afterEach(cleanup);
