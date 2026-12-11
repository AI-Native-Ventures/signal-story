// The one screen check every Signal Story harness runs: desktop/tests/visual/ss-screens.browser.spec.ts (admin, 1440
// wide) and portals/client/tests/visual/client-screens.spec.ts (phone, 390 wide). A harness spec lists its registry
// keys, opens its own page URL and calls checkScreen; the checks themselves live here once so the two cannot drift.
//
// For one registered screen it: reads the board (its copy and its size), draws the screen in a viewport as high as that
// board element, screenshots it, crops the same board from ui-refs/html with tools/pixel/crop-ref.mjs in the SAME
// Chromium (one rasteriser for both sides), compares the pixels with tools/pixel/compare.mjs, and compares the visible
// copy word for word (tools/pixel/ss-copy.mjs). The helpers it uses (how copy is read, how a board is measured) are in
// ss-screen-checks.ts, which has its own tests (desktop/tests/visual/ss-harness.browser.spec.ts).
// Playwright transpiles this file; `expect` is passed in so the spec's own Playwright instance is the one that asserts.
import { mkdirSync } from "node:fs";
import path from "node:path";
import type { Browser, Page, expect as PlaywrightExpect } from "@playwright/test";
import { inkMismatch } from "../../packages/ui/test/helpers.ts";
import { comparePng, describeComparison } from "./compare.mjs";
import { cropRef, snappedScreenshot } from "./crop-ref.mjs";
import { boardOf } from "./ss-board.mjs";
import { collapseText, copyDiff, describeCopyDiff } from "./ss-copy.mjs";
import { readBoard, screenViewport, visibleCopy } from "./ss-screen-checks.ts";

export type CheckScreenArgs = {
  page: Page;
  browser: Browser;
  expect: typeof PlaywrightExpect;
  /** `<surface>/<Board>`, a key of the harness registry. */
  key: string;
  /** The harness page for this key, relative to the Playwright baseURL, for example `/ss-harness.html?screen=admin/SignIn`. */
  url: string;
  /** Only this origin may load: fonts and pictures are local files, so any other request is a failure. */
  harnessOrigin: string;
  /** From limitFor (tools/pixel/ss-limits.mjs). */
  maxRatio: number;
  /** Where a failing comparison writes its diff image. */
  diffDir: string;
  /**
   * Only for a board whose screen is not its first `body > div`, and for a crop screen (REF_SELECTORS in the registry):
   * `selector` and `nth` pick the board element; `board` names the board file when it is not the key's own name (a crop
   * screen draws one part of another board); `shot` is the element of the rendered screen compared with it (default:
   * the whole screen), so the screen may also draw parts the crop leaves out.
   */
  refSelector?: { selector: string; nth?: number; board?: string; shot?: string };
};

/** Run the pixel and copy check of one screen. Call it inside a Playwright `test` whose viewport is the surface's board viewport. */
export async function checkScreen({ page, browser, expect, key, url, harnessOrigin, maxRatio, diffDir, refSelector }: CheckScreenArgs) {
  const refSelectors = refSelector ? { [key]: refSelector } : {};
  const { surface, board } = boardOf(key, refSelectors);
  const selector = refSelector?.selector ?? "body > div";
  const nth = refSelector?.nth ?? 0;
  // A crop screen compares one element of the screen (`shot`) with one element of the board.
  const shot = refSelector?.shot;

  // Nothing but the local harness may load: fonts and pictures are local files.
  const blocked: string[] = [];
  await page.route("**/*", (route) => {
    const requested = route.request().url();
    if (requested.startsWith(harnessOrigin)) return route.continue();
    blocked.push(requested);
    return route.abort();
  });
  const problems: string[] = [];
  page.on("pageerror", (error) => problems.push(`page error: ${error.message}`));
  page.on("console", (message) => {
    if (message.type() === "error") problems.push(`console error: ${message.text()}`);
  });

  // The board first: the screen is drawn in a viewport as high as the board element it is compared with (for a crop
  // entry, the crop's own size), so a `100vh` frame equals the board.
  const boardRead = await readBoard(browser, { surface, board, selector, nth });
  await page.setViewportSize(screenViewport(surface, boardRead.height));

  await page.goto(url);
  await page.locator("[data-screen], [data-screen-error]").first().waitFor();
  const error = await page.locator("[data-screen-error]").allTextContents();
  expect(error, `harness could not render ${key}`).toEqual([]);

  const rootCount = await page.locator("[data-screen]").evaluate((el) => el.childElementCount);
  expect(rootCount, `${key} must render exactly one root element, it rendered ${rootCount}`).toBe(1);
  await page.evaluate(() => document.fonts.ready);
  // Pictures must be decoded before the shot, or the crop holds an empty box.
  await page.evaluate(() => Promise.all([...document.images].map((img) => img.decode().catch(() => undefined))));
  const fonts = await page.evaluate(() => ({
    check: document.fonts.check('15px "DM Sans"'),
    faces: [...document.fonts].map((f) => ({ face: `${f.family} ${f.weight}`, status: f.status })),
  }));
  const notLoaded = fonts.faces.filter((f) => f.status !== "loaded").map((f) => `${f.face}: ${f.status}`);
  expect(fonts.faces.length, "font not loaded: no font faces declared").toBeGreaterThanOrEqual(5);
  expect(notLoaded, `font not loaded: ${notLoaded.join(", ")}`).toEqual([]);
  expect(fonts.check, "font not loaded: DM Sans").toBe(true);

  const actual = await snappedScreenshot(page, page.locator(shot ?? "[data-screen] > *").first());
  // The test's own Chromium crops the board, so the screen and the board use one rasteriser.
  const refPng = await cropRef({ surface, board, selector, nth, browser });

  // Copy check: pixels at 0.5% let a small slip through on a big board, so the words must match exactly.
  // Text a screen reader keeps and the eye does not see (the sr-only lead word of a Notice) is not copy.
  const screenCopy = await page.locator(shot ?? "[data-screen]").first().evaluate(visibleCopy, true);
  expect
    .soft(describeCopyDiff(copyDiff(boardRead.copy, screenCopy)), `copy check (${collapseText(boardRead.copy).slice(0, 60)}...)`)
    .toBe("");

  mkdirSync(diffDir, { recursive: true });
  const id = key.replace("/", "-");
  const result = comparePng(refPng, actual, { maxRatio, diffOut: path.join(diffDir, `${id}.png`) });
  if (process.env.SS_VISUAL_VERBOSE) console.log(`${key} ${JSON.stringify(result)}`);
  const message = result.pass ? "" : describeComparison(result, refPng, actual, { dir: diffDir, id });
  expect(result, message).toMatchObject({ pass: true });
  // pixelmatch ignores antialiased pixels, so a thin stroke can be off by a quarter pixel and still pass.
  expect(inkMismatch(refPng, actual), "ink mass differs from the board").toBeNull();
  expect(blocked, "screen requested a remote URL").toEqual([]);
  expect(problems, "page errors").toEqual([]);
}
