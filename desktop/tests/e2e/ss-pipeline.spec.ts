// The Pipeline board in the real app against a real local relay (P2-T40): a card dragged to another stage, a move the relay
// refuses, a card someone else moved first, and the board reading again by itself.
//
//   SS_E2E_RELAY_BIN=<buzz-relay> SS_E2E_DATABASE_URL=<db with the schema applied> \
//   pnpm -C desktop build:ss-e2e-host   (once)
//   pnpm -C desktop test:ss-app
//
// The relay's rules for a move are checked by its tests (crates/buzz-relay/src/ss/pipeline*); what this checks is that the
// board, the typed client and the relay agree. The database is the run's own test one, seeded with leads. Every address is
// a test one (example.test).
import { expect, type Page, test } from "@playwright/test";
import { launchApp } from "../helpers/ssApp";
import { type LocalRelay, startLocalRelay } from "../helpers/ssRelay";
import { goTo, seedLeads, signIn, sql } from "../helpers/ssSignedIn";

const ADMIN_EMAIL = "ada@example.test";

let relay: LocalRelay;

test.beforeAll(async () => {
  relay = await startLocalRelay({ adminEmail: ADMIN_EMAIL, adminName: "Ada" });
  for (const [email, name] of [
    ["ada2@example.test", "Ada"],
    ["ada3@example.test", "Ada"],
    ["ada4@example.test", "Ada"],
    ["ada5@example.test", "Ada"],
  ])
    relay.addAdmin(email, name);
  seedLeads();
});

test.afterAll(async () => {
  await relay?.stop();
});

const column = (page: Page, name: string) =>
  page.locator("section").filter({
    has: page.getByRole("heading", { name, level: 3 }),
  });

/** The number at the head of a column. */
async function countOf(page: Page, name: string): Promise<number> {
  const head = await column(page, name)
    .locator("header, div")
    .first()
    .innerText();
  const match = head.replace(/,/g, "").match(/\d+/);
  if (!match) throw new Error(`no count in the ${name} column: ${head}`);
  return Number(match[0]);
}

/** The first card of a column: its name, and the element to drag. */
async function firstCard(page: Page, name: string) {
  const card = column(page, name).locator("[draggable='true']").first();
  await expect(card).toBeVisible({ timeout: 30_000 });
  const title = (await card.innerText()).split("\n")[0].trim();
  return { card, title };
}

const stageOf = (title: string) =>
  sql(
    `select stage from ss_businesses where name = '${title.replace(/'/g, "''")}'`,
  );

test("drag_offer_sent_to_lost: the card moves, each count changes by one, and the activity log has the move", async () => {
  const app = await launchApp({ apiBase: relay.url, width: 1440, height: 900 });
  try {
    await signIn(app, relay, ADMIN_EMAIL);
    await goTo(app, "/pipeline");
    const { page } = app;
    const { card, title } = await firstCard(page, "Offer sent");
    const offerBefore = await countOf(page, "Offer sent");
    const lostBefore = await countOf(page, "Lost");

    await card.dragTo(column(page, "Lost"));
    await expect(column(page, "Lost").getByText(title)).toBeVisible();
    // The board read again: the counts are the relay's.
    await expect.poll(() => countOf(page, "Offer sent")).toBe(offerBefore - 1);
    await expect.poll(() => countOf(page, "Lost")).toBe(lostBefore + 1);
    expect(stageOf(title)).toBe("lost");
    expect(
      sql(
        `select count(*) from audit_log a join ss_businesses b on b.id::text = a.target_id
         where a.action = 'pipeline.card_moved' and b.name = '${title.replace(/'/g, "''")}'`,
      ),
    ).toBe("1");
  } finally {
    await app.close();
  }
});

test("drop_on_paying_is_refused: the card goes back, the notice gives the relay's reason, and nothing changed", async () => {
  const app = await launchApp({ apiBase: relay.url, width: 1440, height: 900 });
  try {
    await signIn(app, relay, "ada2@example.test");
    await goTo(app, "/pipeline");
    const { page } = app;
    const { card, title } = await firstCard(page, "Offer sent");
    await card.dragTo(column(page, "Paying"));
    await expect(page.getByRole("alert")).toContainText(
      "A card moves to Paying when the payment arrives.",
    );
    await expect(page.getByRole("alert")).toContainText(
      `Could not move ${title}`,
    );
    await expect(column(page, "Offer sent").getByText(title)).toBeVisible();
    await expect(column(page, "Paying").getByText(title)).toHaveCount(0);
    expect(stageOf(title)).toBe("offer_sent");
  } finally {
    await app.close();
  }
});

test("stale_card: a second window moved the card first, so the first window shows it where it is now", async () => {
  const first = await launchApp({
    apiBase: relay.url,
    width: 1440,
    height: 900,
  });
  const second = await launchApp({
    apiBase: relay.url,
    width: 1440,
    height: 900,
  });
  try {
    await signIn(first, relay, "ada3@example.test");
    await signIn(second, relay, "ada4@example.test");
    await goTo(first, "/pipeline");
    await goTo(second, "/pipeline");
    const a = first.page;
    const b = second.page;
    const { card: cardInA, title } = await firstCard(a, "Offer sent");
    const cardInB = column(b, "Offer sent")
      .getByText(title)
      .locator("xpath=ancestor::*[@draggable='true']");
    await expect(cardInB).toBeVisible({ timeout: 30_000 });

    // The second window moves it to Said Build it; the first still shows it in Offer sent.
    await cardInB.dragTo(column(b, "Said Build it"));
    await expect(column(b, "Said Build it").getByText(title)).toBeVisible();
    await expect.poll(() => stageOf(title)).toBe("said_build_it");

    // The first window now drops it on Lost: the relay answers stage_changed and the window shows the real place.
    await cardInA.dragTo(column(a, "Lost"));
    await expect(column(a, "Said Build it").getByText(title)).toBeVisible({
      timeout: 30_000,
    });
    await expect(column(a, "Lost").getByText(title)).toHaveCount(0);
    expect(stageOf(title)).toBe("said_build_it");
  } finally {
    await second.close();
    await first.close();
  }
});

test("refresh: the board reads again when the window gets focus and every 30 seconds", async () => {
  const app = await launchApp({ apiBase: relay.url, width: 1440, height: 900 });
  try {
    await signIn(app, relay, "ada5@example.test");
    await goTo(app, "/pipeline");
    const { page } = app;
    const { title } = await firstCard(page, "Offer sent");

    // Someone else moves it (straight in the database, as a second computer would through the relay).
    sql(
      `update ss_businesses set stage = 'preview_sent', stage_changed_at = now(), last_activity_at = now()
       where name = '${title.replace(/'/g, "''")}'`,
    );
    // Focus reads at once.
    await page.evaluate(() => window.dispatchEvent(new Event("focus")));
    await expect(column(page, "Preview sent").getByText(title)).toBeVisible({
      timeout: 10_000,
    });

    // And with no focus at all, within a refresh period.
    const { title: second } = await firstCard(page, "Offer sent");
    sql(
      `update ss_businesses set stage = 'preview_sent', stage_changed_at = now(), last_activity_at = now()
       where name = '${second.replace(/'/g, "''")}'`,
    );
    await expect(column(page, "Preview sent").getByText(second)).toBeVisible({
      timeout: 45_000,
    });
  } finally {
    await app.close();
  }
});
