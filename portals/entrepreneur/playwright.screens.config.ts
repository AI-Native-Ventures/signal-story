import { defineConfig } from "@playwright/test";

// Run through `pnpm -C portals/entrepreneur test:screens [--grep Board]`. Pixel and copy check of every screen in
// harness/registry.ts against its board, in Chromium at 390 x 844, plus the harness's own self-test. Port 5644 is this
// app's alone; SS_ENTREPRENEUR_PORT moves it (a second run on the same machine must not reuse someone else's server).
const PORT = Number(process.env.SS_ENTREPRENEUR_PORT ?? 5644);

export default defineConfig({
  testDir: "tests/visual",
  testMatch: /(?:entrepreneur-screens|harness)\.spec\.ts$/,
  outputDir: "test-results/artifacts",
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  retries: 0,
  workers: process.env.CI ? 3 : undefined,
  reporter: [[process.env.CI ? "dot" : "list"]],
  use: {
    baseURL: `http://127.0.0.1:${PORT}`,
    deviceScaleFactor: 1,
    serviceWorkers: "block",
  },
  webServer: {
    // The node that runs this config runs Vite too, so no pnpm or PATH lookup is needed.
    command: `"${process.execPath}" node_modules/vite/bin/vite.js --config vite.config.ts --port ${PORT} --strictPort`,
    url: `http://127.0.0.1:${PORT}/harness/`,
    reuseExistingServer: !process.env.CI,
    stdout: "ignore",
    stderr: "pipe",
    timeout: 60_000,
  },
});
