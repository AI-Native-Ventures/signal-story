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
  // The 3 workers were measured on a 4-vCPU GitHub Linux runner (CI is macOS now, with 3 vCPUs: not re-measured).
  // One worker (a test page plus the crop context, both in the same Chromium) plus its
  // share of the Vite server used about 1.4 cores when measured, so 2 workers left a core idle and 3 fill it.
  // More than that only makes tests wait on each other for the CPU.
  workers: process.env.CI ? 3 : undefined,
  // Quiet on success in CI: one dot per test, details only for failures.
  // SS_PROOF_DIR (opt-in, never set in CI) adds a reporter that records every test result for the proof page.
  reporter: [
    [process.env.CI ? "dot" : "list"],
    ...(process.env.SS_PROOF_DIR ? ([["./test/proof-reporter.mjs"]] as [string][]) : []),
  ],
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
