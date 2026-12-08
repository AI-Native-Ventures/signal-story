// Crop one element from a static design board (ui-refs/html/<surface>/<board>.html).
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { chromium } from "playwright";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");

// Designed sizes: admin 1440 wide; client and entrepreneur portals 390 x 844.
function viewportFor(surface) {
  return surface === "admin" ? { width: 1440, height: 900 } : { width: 390, height: 844 };
}

/**
 * Screenshot of one element, cropped at its pixel-snapped box.
 * Playwright's own element screenshot rounds the box outward, so an element at a fractional x or y (a grid
 * cell 147.75 wide, say) comes out one pixel larger than the same element drawn at a whole pixel. Chrome
 * paints boxes from round(left) to round(right), so this crops exactly that, for the board and the app alike.
 * @param {import("playwright").Page} page
 * @param {import("playwright").Locator} locator
 * @returns {Promise<Buffer>}
 */
export async function snappedScreenshot(page, locator) {
  const box = await locator.evaluate((el) => {
    const r = el.getBoundingClientRect();
    return {
      left: r.left + window.scrollX,
      top: r.top + window.scrollY,
      right: r.right + window.scrollX,
      bottom: r.bottom + window.scrollY,
    };
  });
  const x = Math.round(box.left);
  const y = Math.round(box.top);
  return page.screenshot({
    clip: {
      x,
      y,
      width: Math.max(1, Math.round(box.right) - x),
      height: Math.max(1, Math.round(box.bottom) - y),
    },
    fullPage: true,
    animations: "disabled",
  });
}

/**
 * Element screenshot of a board, as a PNG Buffer.
 * @param {{ surface: string, board: string, selector: string, nth?: number, htmlRoot?: string }} args
 *   htmlRoot defaults to "ui-refs/html", resolved from the repo root.
 * @returns {Promise<Buffer>}
 */
export async function cropRef({ surface, board, selector, nth = 0, htmlRoot = "ui-refs/html" }) {
  const file = path.resolve(repoRoot, htmlRoot, surface, `${board}.html`);
  const browser = await chromium.launch();
  try {
    const context = await browser.newContext({
      viewport: viewportFor(surface),
      deviceScaleFactor: 1,
      serviceWorkers: "block",
    });
    const page = await context.newPage();
    // Boards are static and self-contained: nothing but file: may load.
    await page.route("**/*", (route) =>
      route.request().url().startsWith("file:") ? route.continue() : route.abort(),
    );
    await page.goto(pathToFileURL(file).href);
    await page.evaluate(() => document.fonts.ready);
    return await snappedScreenshot(page, page.locator(selector).nth(nth));
  } finally {
    await browser.close();
  }
}
