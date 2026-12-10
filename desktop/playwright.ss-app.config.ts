import { defineConfig } from "@playwright/test";

// The Signal Story checks that drive the real Electron app (not a browser harness, not the mock bridge).
// Run through `pnpm -C desktop test:ss-app`. Needs COLONY_NATIVE_HOST and a built renderer (dist/) or
// COLONY_ELECTRON_DEV_URL, plus SS_E2E_HOST_WITHOUT_KEYRING=1 for a host built --no-default-features (see
// tests/helpers/ssApp.ts: a launch must never reach the macOS Keychain).
export default defineConfig({
  testDir: "./tests",
  testMatch: ["visual/ss-screens.spec.ts", "e2e/ss-signin.spec.ts"],
  outputDir: "test-results/ss-app/artifacts",
  timeout: 120_000,
  expect: { timeout: 15_000 },
  workers: 1,
  retries: 0,
  forbidOnly: !!process.env.CI,
  reporter: [[process.env.CI ? "dot" : "list"]],
});
