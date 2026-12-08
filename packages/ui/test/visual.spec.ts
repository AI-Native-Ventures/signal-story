import { expect, test } from "@playwright/test";
import { comparePng } from "../../../tools/pixel/compare.mjs";
import { cropRef, snappedScreenshot } from "../../../tools/pixel/crop-ref.mjs";
import { allStories, assertSingleRoot, blockRemote, diffPath, inkMismatch, viewports } from "./helpers.ts";

const stories = (await allStories()).filter((s) => s.ref);

for (const surface of ["admin", "phone"] as const) {
  test.describe(`visual ${surface}`, () => {
    test.use({ viewport: viewports[surface], deviceScaleFactor: 1 });

    for (const story of stories.filter((s) => s.surface === surface)) {
      test(`matches board: ${story.id}`, async ({ page }) => {
        const ref = story.ref;
        if (!ref) throw new Error(`story ${story.id} has no ref`);
        const blocked = await blockRemote(page);
        await page.goto(`/#${story.id}`);
        await page.locator("[data-story]").waitFor();
        await assertSingleRoot(page, story.id);
        await page.evaluate(() => document.fonts.ready);
        // The gallery loads every declared face up front. `document.fonts.check` alone is not enough (it is
        // true for faces that were never requested), so every declared face must also report "loaded".
        const fonts = await page.evaluate(() => ({
          check: document.fonts.check('15px "DM Sans"'),
          faces: [...document.fonts].map((f) => ({ face: `${f.family} ${f.weight}`, status: f.status })),
        }));
        const notLoaded = fonts.faces.filter((f) => f.status !== "loaded").map((f) => `${f.face}: ${f.status}`);
        expect(fonts.faces.length, "font not loaded: no font faces declared").toBeGreaterThanOrEqual(5);
        expect(notLoaded, `font not loaded: ${notLoaded.join(", ")}`).toEqual([]);
        expect(fonts.check, "font not loaded: DM Sans").toBe(true);

        const width = await page.locator("[data-story]").evaluate((el) => el.getBoundingClientRect().width);
        expect(width, "story width is the declared board width").toBe(story.width);

        const actual = await snappedScreenshot(page, page.locator("[data-story] > *").first());
        const refPng = await cropRef(ref);
        const result = comparePng(refPng, actual, { diffOut: diffPath(story.id) });
        if (process.env.SS_VISUAL_VERBOSE) console.log(`${story.id} ${JSON.stringify(result)}`);
        expect(result, JSON.stringify(result)).toMatchObject({ pass: true });
        // pixelmatch ignores antialiased pixels, so a thin stroke can be off by a quarter pixel and still pass.
        expect(inkMismatch(refPng, actual), "ink mass differs from the board").toBeNull();
        expect(blocked, "story requested a remote URL").toEqual([]);
      });
    }
  });
}
