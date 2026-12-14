import { defineConfig } from "@playwright/test";

// The Signal Story checks that drive the real Electron app (not a browser harness, not the mock bridge).
// Run through `pnpm -C desktop test:ss-app`. Needs the keyring-free native host (`pnpm -C desktop build:ss-e2e-host`)
// and a built renderer (dist/) or COLONY_ELECTRON_DEV_URL (see tests/helpers/ssApp.ts: a launch must never reach the
// macOS Keychain, and the launcher reads the host binary to make sure of it).
export default defineConfig({
  testDir: "./tests",
  testMatch: [
    "visual/ss-screens.spec.ts",
    "e2e/ss-signin.spec.ts",
    // Skips itself unless it has its own database (see the spec).
    "e2e/ss-settings-rules.spec.ts",
  ],
  outputDir: "test-results/ss-app/artifacts",
  timeout: 120_000,
  expect: { timeout: 15_000 },
  workers: 1,
  retries: 0,
  forbidOnly: !!process.env.CI,
  reporter: [[process.env.CI ? "dot" : "list"]],
});
