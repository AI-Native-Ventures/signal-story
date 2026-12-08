import { defineConfig } from "@playwright/test";
import { GALLERY_PORT as PORT } from "./test/gallery-port.ts";

// Run through `pnpm -C packages/ui test:visual` (scripts/test-visual.mjs), which also handles `--changed`.
export default defineConfig({
  testDir: "test",
  testMatch: "*.spec.ts",
  outputDir: "test-results/artifacts",
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  retries: 0,
  workers: process.env.CI ? 2 : undefined,
  // Quiet on success in CI: one dot per test, details only for failures.
  reporter: process.env.CI ? "dot" : "list",
  use: {
    baseURL: `http://127.0.0.1:${PORT}`,
    deviceScaleFactor: 1,
    serviceWorkers: "block",
  },
  webServer: {
    // The node that runs this config runs Vite too, so no pnpm or PATH lookup is needed.
    command: `"${process.execPath}" node_modules/vite/bin/vite.js --config vite.config.ts --port ${PORT} --strictPort`,
    url: `http://127.0.0.1:${PORT}`,
    reuseExistingServer: !process.env.CI,
    stdout: "ignore",
    stderr: "pipe",
    timeout: 60_000,
  },
});
