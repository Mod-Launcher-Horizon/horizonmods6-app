/// <reference types="vitest/config" />
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

/** Every web view the app runs in reads .woff2, so the older .woff copies of the fonts stay out of the program. */
const woff2Only = { name: "woff2-only", enforce: "pre" as const, transform: (code: string, id: string) => (/@fontsource.*\.css/.test(id) ? code.replace(/,\s*url\([^)]*\.woff\)\s*format\(['"]woff['"]\)/g, "") : undefined) };

export default defineConfig({
  plugins: [woff2Only, react()],
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  // Some tests wait up to 10 seconds for something the app does on a timer, so a test may take longer than the usual 5.
  test: { environment: "jsdom", setupFiles: ["./src/test-setup.ts"], css: false, globals: false, testTimeout: 15_000 },
});
