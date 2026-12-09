import { defineConfig } from "@playwright/test";

// Run through `pnpm -C desktop test:screens` (scripts/test-ss-screens.mjs), which also handles `--changed`.
const PORT = Number(process.env.SS_HARNESS_PORT ?? 5611);

export default defineConfig({
  // One testMatch for every screens spec: every tests/visual/ss-*.browser.spec.ts (board pixel check, harness tests,
  // per-area behaviour specs) and the behaviour specs that live beside the screens they test
  // (src/ss/screens/**/Name.spec.ts). Patterns are relative to testDir.
  testDir: ".",
  testMatch: [
    "tests/visual/ss-*.browser.spec.ts",
    "src/ss/screens/**/*.spec.ts",
  ],
  outputDir: "test-results/ss-screens/artifacts",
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
    command: `"${process.execPath}" node_modules/vite/bin/vite.js --config vite.ss-harness.config.ts --port ${PORT} --strictPort`,
    url: `http://127.0.0.1:${PORT}/ss-harness.html`,
    reuseExistingServer: !process.env.CI,
    stdout: "ignore",
    stderr: "pipe",
    timeout: 60_000,
  },
});
