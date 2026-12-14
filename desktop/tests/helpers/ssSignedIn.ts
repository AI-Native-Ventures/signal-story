// Shared by the end to end checks that need a signed-in admin and some leads in the run's own test database.
//
// The sign-in is the same one a person does (ss-signin.spec.ts): ask for the emailed link, hand the app the deep link
// the mail holds. The leads are written straight into the run's own database (SS_E2E_DATABASE_URL, one per run, never
// a shared one) because the relay has no route that makes a thousand leads. Test database only.
import { spawnSync } from "node:child_process";
import { expect } from "@playwright/test";
import type { SsApp } from "./ssApp";
import type { LocalRelay } from "./ssRelay";

/**
 * The database name in a connection URL, or "" when it cannot be read.
 * The seed truncates with cascade, so nothing here may run against a database whose name does not say it is disposable.
 */
function databaseNameOf(url: string): string {
  try {
    return new URL(url).pathname.replace(/^\//, "");
  } catch {
    return "";
  }
}

/** Run SQL in the run's own test database; throws with psql's words when it fails. Returns psql's output. */
export function sql(statement: string): string {
  const databaseUrl = process.env.SS_E2E_DATABASE_URL;
  if (!databaseUrl) throw new Error("SS_E2E_DATABASE_URL must be set");
  const databaseName = databaseNameOf(databaseUrl);
  if (!/(test|e2e)/i.test(databaseName))
    throw new Error(
      `SS_E2E_DATABASE_URL names database "${databaseName}": refuse to run destructive seed SQL ` +
        "against a database whose name does not contain test or e2e",
    );
  const run = spawnSync(
    "psql",
    [databaseUrl, "-v", "ON_ERROR_STOP=1", "-At", "-c", statement],
    { encoding: "utf8" },
  );
  if (run.status !== 0)
    throw new Error(`psql failed: ${run.stderr}${run.stdout}`);
  return run.stdout.trim();
}

/** The seven lead tabs and how many leads each holds in the seed: they add up to 1,120. */
export const SEED_COUNTS = {
  notContacted: 32,
  offerSent: 890,
  saidBuildIt: 31,
  previewSent: 53,
  withEntrepreneur: 14,
  paying: 42,
  lost: 58,
} as const;

/** The total the Leads list shows as "of 1,120". */
export const SEED_TOTAL = Object.values(SEED_COUNTS).reduce((a, b) => a + b, 0);

/**
 * Writes the seed (after clearing the businesses a spec before it left): accepted leads in each tab (so the counts, the pages and the tabs have something to show), newest
 * activity first by their number. Numbers are 2771xxxxxxx; names are "Seed Lead n".
 */
export function seedLeads(): void {
  const tabs: [string, number, string, boolean][] = [
    ["not_contacted", SEED_COUNTS.notContacted, "nc", false],
    ["offer_sent", SEED_COUNTS.offerSent, "os", false],
    ["said_build_it", SEED_COUNTS.saidBuildIt, "sb", false],
    ["preview_sent", SEED_COUNTS.previewSent, "ps", false],
    // With an entrepreneur: any open stage with an entrepreneur on it.
    ["offer_sent", SEED_COUNTS.withEntrepreneur, "we", true],
    ["paying", SEED_COUNTS.paying, "pa", false],
    ["lost", SEED_COUNTS.lost, "lo", false],
  ];
  let offset = 0;
  const parts = tabs.map(([stage, count, key, withEntrepreneur]) => {
    const from = offset + 1;
    offset += count;
    return `insert into ss_businesses
      (name, contact_name, wa_id, industry_id, location, dedupe_key, source, fit_score, stage, accepted_at,
       last_activity_at, entrepreneur_id, lost_reason)
      select 'Seed Lead ' || n, 'Owner ' || n, '2771' || lpad(n::text, 7, '0'), 'upholstery', 'Soweto',
             'seed-${key}-' || n, 'scout', 90, '${stage}', now(),
             now() - (n || ' seconds')::interval,
             ${withEntrepreneur ? "gen_random_uuid()" : "null"},
             ${stage === "lost" ? "'Not interested'" : "null"}
      from generate_series(${from}, ${offset}) as n;`;
  });
  // Every spec of a run shares the run's one database and each wants exactly this seed: start from no businesses (and what
  // hangs off them), so a second spec does not meet the first one's moves and additions.
  sql(`truncate ss_businesses cascade;\n${parts.join("\n")}`);
}

function deepLinkFrom(mailLink: string): string {
  const token = new URL(mailLink).searchParams.get("t");
  expect(token, "the mail link carries a token").toMatch(/^[A-Za-z0-9_-]{43}$/);
  return `signalstory://auth?t=${token}`;
}

/**
 * Signs `email` in on this app the way a person does and waits for the first page after it. The relay allows one link per
 * address every 30 seconds: give each computer its own address.
 */
export async function signIn(
  app: SsApp,
  relay: LocalRelay,
  email: string,
): Promise<void> {
  const { page } = app;
  await expect(page.getByRole("heading", { name: "Sign in" })).toBeVisible({
    timeout: 60_000,
  });
  await page.getByLabel("Email").fill(email);
  await page
    .getByRole("button", { name: "Email me a link to sign in" })
    .click();
  await expect(
    page.getByRole("heading", { name: "Check your email" }),
  ).toBeVisible();
  await expect
    .poll(
      async () =>
        (
          await fetch(
            `${relay.url}/api/ss/test/last-mail?to=${encodeURIComponent(email)}`,
          )
        ).status,
      { timeout: 15_000 },
    )
    .toBe(200);
  const mail = await relay.lastMail(email);
  await app.openDeepLink(deepLinkFrom(mail.link as string));
  await expect(
    page.getByRole("heading", { name: "Set up this computer" }),
  ).toBeVisible({ timeout: 30_000 });
}

/** Goes to an address inside the app (the app routes by hash). */
export async function goTo(app: SsApp, path: string): Promise<void> {
  await app.page.evaluate((hash) => {
    window.location.hash = hash;
  }, `#${path}`);
}
