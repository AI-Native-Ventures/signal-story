import { expect, test } from "@playwright/test";
import { comparePng } from "../../../tools/pixel/compare.mjs";
import { allStories, assertSingleRoot, blockRemote, viewports } from "./helpers.ts";

// Interactive stories only. Icons are not interactive, so this loop is empty until the first control
// story arrives (Task 10); an empty loop registers no tests and does not fail the run, because the
// visual spec still has tests.
const stories = (await allStories()).filter((s) => s.interactive);

for (const surface of ["admin", "phone"] as const) {
  test.describe(`focus ${surface}`, () => {
    test.use({ viewport: viewports[surface], deviceScaleFactor: 1 });

    for (const story of stories.filter((s) => s.surface === surface)) {
      test(`focus is visible: ${story.id}`, async ({ page }) => {
        const blocked = await blockRemote(page);
        await page.goto(`/#${story.id}`);
        await page.locator("[data-story]").waitFor();
        await assertSingleRoot(page, story.id);
        await page.evaluate(() => document.fonts.ready);
        const before = await page.locator("[data-story]").screenshot({ animations: "disabled" });
        await page.keyboard.press("Tab");
        const after = await page.locator("[data-story]").screenshot({ animations: "disabled" });
        expect(comparePng(before, after).diffPixels).toBeGreaterThan(0);
        expect(blocked, "story requested a remote URL").toEqual([]);
      });
    }
  });
}
