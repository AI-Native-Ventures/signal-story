// Rules and timers against a real local relay (P6-T58). The page, the typed client and the relay are the real ones; the page is
// drawn in jsdom, not in the Electron window (the window cannot reach this page yet: its computer services arrive with
// P1-T14b), so this spec never launches the app and never reaches the OS key store.
//
//   SS_E2E_RELAY_BIN=<buzz-relay> SS_E2E_RULES_DATABASE_URL=<an empty database, only for this spec> \
//   pnpm -C desktop exec playwright test --config=playwright.ss-app.config.ts tests/e2e/ss-settings-rules.spec.ts
//
// The database must not be the one `ss-signin.spec.ts` uses: the relay's first admin can be created only once per database.
// The checks themselves are in src/ss/settings/rules/RulesTimersRoute.relay.test.mjs:
//   - change quiet hours and sending hours, Save once, reload: both persist, two setting.changed rows
//   - a stale value from another admin gives the 409 message and keeps the typed values
//   - a section the relay refuses shows its error and the other sections stay saved
import { spawnSync } from "node:child_process";
import path from "node:path";
import { expect, test } from "@playwright/test";

const databaseUrl = process.env.SS_E2E_RULES_DATABASE_URL;
const relayBin = process.env.SS_E2E_RELAY_BIN;

test.skip(
  !databaseUrl || !relayBin,
  "needs SS_E2E_RELAY_BIN and SS_E2E_RULES_DATABASE_URL (its own empty database)",
);

test("Rules and timers: the page saves through the real relay", () => {
  const desktop = path.resolve(import.meta.dirname, "../..");
  const run = spawnSync(
    process.execPath,
    [
      "--import",
      "./test-loader.mjs",
      "--experimental-strip-types",
      "--test",
      "src/ss/settings/rules/RulesTimersRoute.relay.test.mjs",
    ],
    {
      cwd: desktop,
      encoding: "utf8",
      timeout: 240_000,
      env: {
        ...process.env,
        SS_E2E_RELAY_BIN: relayBin,
        SS_E2E_DATABASE_URL: databaseUrl,
      },
    },
  );
  expect(run.status, `${run.stdout}\n${run.stderr}`).toBe(0);
  // The node runner prints TAP ("# pass 4") or the spec reporter ("pass 4") by environment.
  expect(run.stdout).toMatch(/pass 4/);
  expect(run.stdout).toMatch(/fail 0/);
});
