// Pixel check for Signal Story screens, in a browser (Chromium), against fixture data.
// For every entry in the screen registry: open the harness, screenshot the screen, crop the same board from
// ui-refs/html with the Phase 0 tools (tools/pixel/crop-ref.mjs, in the SAME Chromium, so both sides use one
// rasteriser), and compare with tools/pixel/compare.mjs at 0.5% (the same comparer packages/ui uses).
// Run through `pnpm -C desktop test:screens` (scripts/test-ss-screens.mjs): it handles --changed and --grep.
import { mkdirSync } from "node:fs";
import path from "node:path";
import { expect, test } from "@playwright/test";
import { inkMismatch } from "../../../packages/ui/test/helpers.ts";
import {
  comparePng,
  describeComparison,
} from "../../../tools/pixel/compare.mjs";
import { cropRef, snappedScreenshot } from "../../../tools/pixel/crop-ref.mjs";
import {
  collapseText,
  copyDiff,
  describeCopyDiff,
} from "../../scripts/ss-copy.mjs";
import { boardOf } from "../../scripts/ss-board.mjs";
import { limitFor } from "../../scripts/ss-limits.mjs";
import { REF_SELECTORS, SCREENS } from "../../src/ss/harness/screens.ts";
import {
  boardViewport,
  readBoard,
  screenViewport,
  visibleCopy,
} from "./ss-screen-checks.ts";

/**
 * Screens are held to 0.1% differing pixels (the spec allows 0.5%; on a 1440 wide board that is thousands of pixels).
 * A screen gets a looser limit, never above 0.5%, only by a named entry here with a one-line reason. Do not copy an entry as a precedent.
 * Example: "admin/Map": { maxRatio: 0.003, reason: "map tiles anti-alias differently on each GPU" },
 */
const PINNED: Record<string, { maxRatio: number; reason: string }> = {
  "admin/AddLead": {
    maxRatio: 0.004,
    reason:
      "temporary until the board is redrawn (R33): it draws Add lead orange beside the duplicate notice, the screen is disabled (grey)",
  },
  // Temporary: the board draws Send ready (orange) on an empty box, the screen draws it disabled (0.155% measured).
  "admin/Messages": {
    maxRatio: 0.002,
    reason:
      "until the admin/Messages board redraws Send disabled (docs board batch 6, item 42)",
  },
  // The note box is the library TextArea at 15/400. The TrialReview board draws its textarea at 15/500 (0.19% measured), and so does the
  // PreviewReview board, so not every other board uses 400. Both go on the owner's board-correction list (redraw at 400); drop this pin after.
  "admin/TrialReview": {
    maxRatio: 0.002,
    reason:
      "R110: board textarea weight 500 vs library 400; board correction pending",
  },
};
const registered = Object.keys(SCREENS);

const HARNESS_ORIGIN = `http://127.0.0.1:${process.env.SS_HARNESS_PORT ?? "5611"}/`;
const diffDir = path.resolve(
  import.meta.dirname,
  "../../test-results/ss-screens/diffs",
);

// `pnpm test:screens --changed` and SS_SCREENS=a/B,c/D narrow the run to these entries.
const only = process.env.SS_SCREENS
  ? new Set(process.env.SS_SCREENS.split(",").filter(Boolean))
  : null;
const keys = Object.keys(SCREENS).filter((key) => !only || only.has(key));

for (const surface of ["admin", "client", "entrepreneur"] as const) {
  const inSurface = keys.filter((key) => key.startsWith(`${surface}/`));
  if (inSurface.length === 0) continue;
  test.describe(`screens ${surface}`, () => {
    test.use({ viewport: boardViewport(surface), deviceScaleFactor: 1 });

    for (const key of inSurface) {
      test(`matches board: ${key}`, async ({ page, browser }) => {
        const { board } = boardOf(key, REF_SELECTORS);
        // A crop screen compares one element of the screen (`shot`) with one element of the board.
        const shot = REF_SELECTORS[key]?.shot;
        // Nothing but the local harness may load: fonts and pictures are local files.
        const blocked: string[] = [];
        await page.route("**/*", (route) => {
          const url = route.request().url();
          if (url.startsWith(HARNESS_ORIGIN)) return route.continue();
          blocked.push(url);
          return route.abort();
        });
        const problems: string[] = [];
        page.on("pageerror", (error) =>
          problems.push(`page error: ${error.message}`),
        );
        page.on("console", (message) => {
          if (message.type() === "error")
            problems.push(`console error: ${message.text()}`);
        });

        // The board first: the screen is drawn in a viewport as high as the board element it is compared with (for a
        // crop entry, the crop's own size), so a `100vh` frame equals the board.
        const selector = REF_SELECTORS[key]?.selector ?? "body > div";
        const nth = REF_SELECTORS[key]?.nth ?? 0;
        const boardRead = await readBoard(browser, {
          surface,
          board,
          selector,
          nth,
        });
        await page.setViewportSize(screenViewport(surface, boardRead.height));

        await page.goto(`/ss-harness.html?screen=${encodeURIComponent(key)}`);
        await page
          .locator("[data-screen], [data-screen-error]")
          .first()
          .waitFor();
        const error = await page
          .locator("[data-screen-error]")
          .allTextContents();
        expect(error, `harness could not render ${key}`).toEqual([]);

        const rootCount = await page
          .locator("[data-screen]")
          .evaluate((el) => el.childElementCount);
        expect(
          rootCount,
          `${key} must render exactly one root element, it rendered ${rootCount}`,
        ).toBe(1);
        await page.evaluate(() => document.fonts.ready);
        // Pictures must be decoded before the shot, or the crop holds an empty box.
        await page.evaluate(() =>
          Promise.all(
            [...document.images].map((img) =>
              img.decode().catch(() => undefined),
            ),
          ),
        );
        const fonts = await page.evaluate(() => ({
          check: document.fonts.check('15px "DM Sans"'),
          faces: [...document.fonts].map((f) => ({
            face: `${f.family} ${f.weight}`,
            status: f.status,
          })),
        }));
        const notLoaded = fonts.faces
          .filter((f) => f.status !== "loaded")
          .map((f) => `${f.face}: ${f.status}`);
        expect(
          fonts.faces.length,
          "font not loaded: no font faces declared",
        ).toBeGreaterThanOrEqual(5);
        expect(notLoaded, `font not loaded: ${notLoaded.join(", ")}`).toEqual(
          [],
        );
        expect(fonts.check, "font not loaded: DM Sans").toBe(true);

        const actual = await snappedScreenshot(
          page,
          page.locator(shot ?? "[data-screen] > *").first(),
        );
        // The test's own Chromium crops the board, so the screen and the board use one rasteriser.
        const refPng = await cropRef({
          surface,
          board,
          selector,
          nth,
          browser,
        });

        // Copy check: pixels at 0.5% let a small slip through on a big board, so the words must match exactly.
        // Text a screen reader keeps and the eye does not see (the sr-only lead word of a Notice) is not copy.
        const screenCopy = await page
          .locator(shot ?? "[data-screen]")
          .first()
          .evaluate(visibleCopy, true);
        expect
          .soft(
            describeCopyDiff(copyDiff(boardRead.copy, screenCopy)),
            `copy check (${collapseText(boardRead.copy).slice(0, 60)}...)`,
          )
          .toBe("");

        mkdirSync(diffDir, { recursive: true });
        const id = key.replace("/", "-");
        const result = comparePng(refPng, actual, {
          maxRatio: limitFor(key, PINNED, registered),
          diffOut: path.join(diffDir, `${id}.png`),
        });
        if (process.env.SS_VISUAL_VERBOSE)
          console.log(`${key} ${JSON.stringify(result)}`);
        const message = result.pass
          ? ""
          : describeComparison(result, refPng, actual, { dir: diffDir, id });
        expect(result, message).toMatchObject({ pass: true });
        // pixelmatch ignores antialiased pixels, so a thin stroke can be off by a quarter pixel and still pass.
        expect(
          inkMismatch(refPng, actual),
          "ink mass differs from the board",
        ).toBeNull();
        expect(blocked, "screen requested a remote URL").toEqual([]);
        expect(problems, "page errors").toEqual([]);
      });
    }
  });
}
