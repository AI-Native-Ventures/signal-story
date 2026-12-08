import { expect, test } from "@playwright/test";
import { cropRef, snappedScreenshot } from "../../../tools/pixel/crop-ref.mjs";
import {
  allStories,
  assertSingleRoot,
  blockRemote,
  captureProof,
  captureStoryIndex,
  compareStory,
  cropArgs,
  inkMismatch,
  viewports,
} from "./helpers.ts";

const everyStory = await allStories();
// Opt-in (SS_PROOF_DIR): lets the proof builder count stories that have no board ref. Nothing happens when unset.
captureStoryIndex(everyStory);
const stories = everyStory.filter((s) => s.ref);

for (const surface of ["admin", "phone"] as const) {
  test.describe(`visual ${surface}`, () => {
    test.use({ viewport: viewports[surface], deviceScaleFactor: 1 });

    for (const story of stories.filter((s) => s.surface === surface)) {
      test(`matches board: ${story.id}`, async ({ page, browser }) => {
        const ref = story.ref;
        if (!ref) throw new Error(`story ${story.id} has no ref`);
        const blocked = await blockRemote(page);
        await page.goto(`/#${story.id}`);
        await page.locator("[data-story]").waitFor();
        await assertSingleRoot(page, story.id);
        await page.evaluate(() => document.fonts.ready);
        // Pictures (agent portraits) must be decoded before the shot, or the crop holds an empty box.
        await page.evaluate(() => Promise.all([...document.images].map((img) => img.decode().catch(() => undefined))));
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
        // The worker's own Chromium is reused for the crop: launching one per story was a third of the crop time.
        const refPng = await cropRef({ ...cropArgs(story), browser });
        const { result, message } = compareStory(story.id, refPng, actual);
        // Opt-in (SS_PROOF_DIR): keeps ref, render and diff for the proof page, pass or fail. Nothing happens when unset.
        captureProof(story, refPng, actual, result);
        if (process.env.SS_VISUAL_VERBOSE) console.log(`${story.id} ${JSON.stringify(result)}`);
        // On a size mismatch the message names both sizes and both crops are saved (see compareStory).
        expect(result, message).toMatchObject({ pass: true });
        // pixelmatch ignores antialiased pixels, so a thin stroke can be off by a quarter pixel and still pass.
        expect(inkMismatch(refPng, actual), "ink mass differs from the board").toBeNull();
        expect(blocked, "story requested a remote URL").toEqual([]);
      });
    }
  });
}
