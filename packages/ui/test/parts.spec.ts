import { type Page, expect, test } from "@playwright/test";
import { allStories, assertSingleRoot, blockRemote, familySelected, viewports } from "./helpers.ts";

// A run narrowed to other story files (SS_STORY_FILES) has nothing to say about this file.
test.skip(!(await familySelected("parts.stories.tsx")), "parts.stories.tsx is not in this run");

// Semantics of the parts several screens share. The pixel checks are in visual.spec.ts (stories "parts-*").

const all = (await allStories()).filter((s) => s.id.startsWith("parts-"));

async function open(page: Page, id: string) {
  await page.setViewportSize(viewports.admin);
  const blocked = await blockRemote(page);
  await page.goto(`/#${id}`);
  await page.locator("[data-story]").waitFor();
  await assertSingleRoot(page, id);
  await page.evaluate(() => document.fonts.ready);
  return blocked;
}

test("every parts story has one root", async ({ page }) => {
  for (const story of all) await open(page, story.id);
});

test("visually hidden text names the control and draws nothing", async ({ page }) => {
  await open(page, "parts-live-visually-hidden");
  const link = page.getByRole("link", { name: "Open Acme Hair" });
  await expect(link).toBeVisible();
  const hidden = link.locator("span").last();
  const box = await hidden.boundingBox();
  expect(box?.width).toBeLessThanOrEqual(1);
  expect(box?.height).toBeLessThanOrEqual(1);
  // The link is as wide as its visible word and padding: the hidden name takes no room.
  const width = await link.evaluate((el) => el.getBoundingClientRect().width);
  expect(width).toBeLessThan(70);
});

test("fact rows are a description list: each label is paired with its value", async ({ page }) => {
  await open(page, "parts-fact-rows");
  const pairs = await page.locator("dl.ss-fact-rows").evaluate((dl) =>
    [...dl.querySelectorAll("dt")].map((dt) => [dt.textContent, dt.nextElementSibling?.tagName, dt.nextElementSibling?.textContent]),
  );
  expect(pairs).toEqual([
    ["Since", "DD", "Today, 10:12"],
    ["Waiting because of it", "DD", "2 clients going live"],
    ["Everything else", "DD", "Still running"],
  ]);
});

test("check list: each tick is read as Done", async ({ page }) => {
  await open(page, "parts-check-list");
  await expect(page.getByRole("img", { name: "Done" })).toHaveCount(3);
});

test("the admin scrim page has the nav and one main landmark on the scrim colour", async ({ page }) => {
  await open(page, "parts-live-admin-scrim-shell");
  await expect(page.getByRole("navigation", { name: "Admin" })).toBeVisible();
  const main = page.getByRole("main");
  await expect(main).toHaveCount(1);
  const background = await main.evaluate((el) => getComputedStyle(el).backgroundColor);
  expect(background).toBe("rgb(217, 217, 222)");
});
