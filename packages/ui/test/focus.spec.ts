import { type Locator, type Page, expect, test } from "@playwright/test";
import { assertSingleRoot, blockRemote, familySelected, viewports } from "./helpers.ts";

// Explicit focus ring checks for the controls the generic focus test (interaction.spec.ts) cannot judge alone. That test
// tabs once and asks whether the story's picture changed; it cannot see the second stop of a control (the voice note's
// waveform slider), and it cannot tell a ring from any other change. Here each control is reached with the keyboard and
// its computed outline is the ring every interactive component draws: 3px solid, offset 3px, #C2500A.

const selected = {
  status: await familySelected("status.stories.tsx"),
  shells: await familySelected("shells.stories.tsx"),
  surfaces: await familySelected("surfaces.stories.tsx"),
  lists: await familySelected("lists.stories.tsx"),
};

const RING = { style: "solid", width: "3px", offset: "3px", color: "rgb(194, 80, 10)" };

const ringOf = (el: Locator) =>
  el.evaluate((node) => {
    const c = getComputedStyle(node);
    return { style: c.outlineStyle, width: c.outlineWidth, offset: c.outlineOffset, color: c.outlineColor };
  });

async function open(page: Page, id: string, surface: "admin" | "phone") {
  await page.setViewportSize(viewports[surface]);
  const blocked = await blockRemote(page);
  await page.goto(`/#${id}`);
  await page.locator("[data-story]").waitFor();
  await assertSingleRoot(page, id);
  await page.evaluate(() => document.fonts.ready);
  return blocked;
}

/** Tabs until the control is focused (at most `limit` presses), then returns whether it matched `:focus-visible`. */
async function tabTo(page: Page, control: Locator, limit = 6) {
  for (let i = 0; i < limit; i++) {
    await page.keyboard.press("Tab");
    if (await control.evaluate((el) => el === document.activeElement)) break;
  }
  await expect(control).toBeFocused();
  expect(await control.evaluate((el) => el.matches(":focus-visible")), "keyboard focus is :focus-visible").toBe(true);
}

test.describe("voice note player", () => {
  test.skip(!selected.status, "status.stories.tsx is not in this run");

  test("the play button and the waveform slider both draw the focus ring", async ({ page }) => {
    const blocked = await open(page, "status-live-audio-player", "admin");
    const play = page.getByRole("button", { name: "Play" });
    const wave = page.getByRole("slider");
    await tabTo(page, play);
    expect(await ringOf(play), "play button").toEqual(RING);
    await tabTo(page, wave);
    expect(await ringOf(wave), "waveform slider").toEqual(RING);
    expect(blocked).toEqual([]);
  });
});

test.describe("pill links", () => {
  test.skip(!selected.shells, "shells.stories.tsx is not in this run");

  test("every pill in the browser pages nav draws the focus ring", async ({ page }) => {
    await open(page, "shells-live-pill-nav", "admin");
    const pills = page.getByRole("navigation", { name: "Browser pages" }).getByRole("link");
    const count = await pills.count();
    expect(count).toBe(5);
    for (let i = 0; i < count; i++) {
      await tabTo(page, pills.nth(i));
      expect(await ringOf(pills.nth(i)), `pill ${i + 1}`).toEqual(RING);
    }
  });
});

test.describe("stat tile link", () => {
  test.skip(!selected.surfaces, "surfaces.stories.tsx is not in this run");

  test("the outlined stat tile that is a link draws the focus ring", async ({ page }) => {
    await open(page, "surfaces-live-stat-link", "admin");
    const tile = page.getByRole("link", { name: /25 November run/ });
    await tabTo(page, tile);
    expect(await ringOf(tile)).toEqual(RING);
  });
});

test.describe("hairline row link", () => {
  test.skip(!selected.lists, "lists.stories.tsx is not in this run");

  for (const [id, surface, name] of [
    ["lists-live-row-link-admin", "admin", /Corner Bakery/],
    ["lists-live-row-link-phone", "phone", /25 November 2026/],
  ] as const) {
    test(`a row that is a link draws the focus ring: ${id}`, async ({ page }) => {
      await open(page, id, surface);
      const row = page.getByRole("link", { name });
      await tabTo(page, row);
      expect(await ringOf(row)).toEqual(RING);
    });
  }
});
