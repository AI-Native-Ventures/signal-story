// The leads pages in the real app against a real local relay (P2-T39): the list and its pager, adding a lead twice, and
// marking a lead lost.
//
//   SS_E2E_RELAY_BIN=<buzz-relay> SS_E2E_DATABASE_URL=<db with the schema applied> \
//   pnpm -C desktop build:ss-e2e-host   (once)
//   pnpm -C desktop test:ss-app
//
// The relay's own rules are checked by its tests (crates/buzz-relay/src/ss/leads*.rs); what this checks is that the
// screens, the typed client and the relay agree. The database is the run's own test one, with a seed of 1,120 leads.
// Every address is a test one (example.test).
import { expect, test } from "@playwright/test";
import { launchApp } from "../helpers/ssApp";
import { type LocalRelay, startLocalRelay } from "../helpers/ssRelay";
import {
  goTo,
  SEED_COUNTS,
  SEED_TOTAL,
  seedLeads,
  signIn,
  sql,
} from "../helpers/ssSignedIn";

const ADMIN_EMAIL = "ada@example.test";

let relay: LocalRelay;

test.beforeAll(async () => {
  relay = await startLocalRelay({ adminEmail: ADMIN_EMAIL, adminName: "Ada" });
  seedLeads();
});

test.afterAll(async () => {
  await relay?.stop();
});

const chipCount = (page: import("@playwright/test").Page, label: string) =>
  page
    .locator("button[aria-pressed]")
    .filter({ hasText: label })
    .locator("span")
    .last();

test("tabs_match_counts: every tab shows the figure the relay counts, and they add up to All stages", async () => {
  const app = await launchApp({ apiBase: relay.url, width: 1440, height: 900 });
  try {
    await signIn(app, relay, ADMIN_EMAIL);
    await goTo(app, "/discovery/leads");
    const { page } = app;
    await expect(
      page.getByText(`1 to 8 of ${SEED_TOTAL.toLocaleString("en-US")}`),
    ).toBeVisible({
      timeout: 30_000,
    });
    const labels: [string, number][] = [
      ["All stages", SEED_TOTAL],
      ["Not contacted", SEED_COUNTS.notContacted],
      ["Offer sent", SEED_COUNTS.offerSent],
      ["Said Build it", SEED_COUNTS.saidBuildIt],
      ["Preview sent", SEED_COUNTS.previewSent],
      ["With an entrepreneur", SEED_COUNTS.withEntrepreneur],
      ["Paying", SEED_COUNTS.paying],
      ["Lost", SEED_COUNTS.lost],
    ];
    for (const [label, count] of labels)
      await expect(chipCount(page, label)).toHaveText(
        count.toLocaleString("en-US"),
      );

    // A tab asks the relay for its own leads: its pager line is the tab's own count.
    await page
      .locator("button[aria-pressed]")
      .filter({ hasText: "Paying" })
      .click();
    await expect(
      page.getByText(`1 to 8 of ${SEED_COUNTS.paying}`),
    ).toBeVisible();
  } finally {
    await app.close();
  }
});

test("pager_round_trip: 1 to 8 of 1,120, Next to 9 to 16, Previous back to the first page", async () => {
  const app = await launchApp({ apiBase: relay.url, width: 1440, height: 900 });
  try {
    await signIn(app, relay, "ada2@example.test");
    await goTo(app, "/discovery/leads");
    const { page } = app;
    const rows = page.locator("tbody tr");
    await expect(page.getByText("1 to 8 of 1,120")).toBeVisible({
      timeout: 30_000,
    });
    await expect(rows).toHaveCount(8);
    const firstPage = await rows.allInnerTexts();

    await page.getByRole("button", { name: "Next" }).click();
    await expect(page.getByText("9 to 16 of 1,120")).toBeVisible();
    await expect(rows).toHaveCount(8);
    const secondPage = await rows.allInnerTexts();
    expect(secondPage).not.toEqual(firstPage);

    await page.getByRole("button", { name: "Previous" }).click();
    await expect(page.getByText("1 to 8 of 1,120")).toBeVisible();
    expect(await rows.allInnerTexts()).toEqual(firstPage);
  } finally {
    await app.close();
  }
});

test("add_then_duplicate: a lead is added, and the same number written another way is turned away with a way to the first", async () => {
  const app = await launchApp({ apiBase: relay.url, width: 1440, height: 900 });
  try {
    await signIn(app, relay, "ada3@example.test");
    const { page } = app;
    const fillAndAdd = async (number: string) => {
      await goTo(app, "/discovery/leads/add");
      await page.getByLabel("Business name").fill("Sunrise Upholstery");
      await page.getByLabel("Contact name").fill("Lerato Dube");
      await page.getByLabel("WhatsApp number").fill(number);
      await page.getByLabel("Industry").fill("upholstery");
      await page.getByLabel("Location").fill("Tembisa");
      await page.getByRole("button", { name: "Add lead" }).last().click();
    };
    await fillAndAdd("079 555 0176");
    // The new lead's own page opens.
    await expect(
      page.getByRole("heading", { name: "Sunrise Upholstery" }),
    ).toBeVisible({
      timeout: 30_000,
    });
    const firstUrl = page.url();

    await fillAndAdd("+27 79 555 0176");
    await expect(
      page.getByText("This business already exists in Leads."),
    ).toBeVisible();
    await page.getByText("Open the existing record").click();
    await expect(
      page.getByRole("heading", { name: "Sunrise Upholstery" }),
    ).toBeVisible();
    expect(page.url()).toBe(firstUrl);
    // One business, however many times it was typed.
    expect(
      sql("select count(*) from ss_businesses where wa_id = '27795550176'"),
    ).toBe("1");
  } finally {
    await app.close();
  }
});

test("mark_lost: a reason moves the lead to the Lost tab and writes the activity line", async () => {
  const app = await launchApp({ apiBase: relay.url, width: 1440, height: 900 });
  try {
    await signIn(app, relay, "ada4@example.test");
    await goTo(app, "/discovery/leads");
    const { page } = app;
    await expect(page.getByText("of 1,12")).toBeVisible({ timeout: 30_000 });
    const lostBefore = Number(
      sql("select count(*) from ss_businesses where stage = 'lost'"),
    );

    // The newest not-contacted lead.
    await page
      .locator("button[aria-pressed]")
      .filter({ hasText: "Not contacted" })
      .click();
    const first = page.locator("tbody tr").first();
    const name = (await first.locator("a, button").first().innerText()).trim();
    await first.getByRole("button", { name: "Review lead" }).click();
    await expect(page.getByRole("heading", { name })).toBeVisible();

    await page.getByRole("button", { name: "Mark as lost" }).click();
    const dialog = page.getByRole("dialog");
    await dialog.getByRole("button", { name: "Too expensive" }).click();
    await dialog.getByRole("button", { name: "Mark as lost" }).click();
    await expect(page.getByText("Marked as lost: Too expensive")).toBeVisible({
      timeout: 30_000,
    });

    expect(
      Number(sql("select count(*) from ss_businesses where stage = 'lost'")),
    ).toBe(lostBefore + 1);
    expect(
      sql(
        `select count(*) from audit_log a join ss_businesses b on b.id::text = a.target_id
         where a.action = 'pipeline.card_moved' and b.name = '${name.replace(/'/g, "''")}'`,
      ),
    ).toBe("1");

    // The list agrees: the Lost tab holds one more.
    await goTo(app, "/discovery/leads");
    await expect(chipCount(page, "Lost")).toHaveText(String(lostBefore + 1));
  } finally {
    await app.close();
  }
});
