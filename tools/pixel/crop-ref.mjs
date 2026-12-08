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
 * Screenshot of one element, cropped at its pixel-snapped box, with the element on the pixel grid.
 * Playwright's own element screenshot rounds the box outward, so an element at a fractional x or y (a grid
 * cell 147.75 wide, say) comes out one pixel larger than the same element drawn at a whole pixel. And Chrome
 * paints a box from round(left) to round(right), so the same 147.75 wide box paints 147 or 148 wide depending
 * on where its left edge falls. To compare a board element with an app element drawn at the page origin, both
 * must sit on the same pixel phase: this first moves the page by the element's fractional offset (the board
 * is only moved in this throwaway page), then crops round(left) to round(right) and round(top) to round(bottom).
 * @param {import("playwright").Page} page
 * @param {import("playwright").Locator} locator
 * @returns {Promise<Buffer>}
 */
export async function snappedScreenshot(page, locator) {
  const measure = () =>
    locator.evaluate((el) => {
      const r = el.getBoundingClientRect();
      return {
        left: r.left + window.scrollX,
        top: r.top + window.scrollY,
        right: r.right + window.scrollX,
        bottom: r.bottom + window.scrollY,
      };
    });
  const first = await measure();
  const dx = Math.round(first.left) - first.left;
  const dy = Math.round(first.top) - first.top;
  if (dx !== 0 || dy !== 0) {
    await page.evaluate(
      ([x, y]) => {
        const root = document.documentElement;
        root.style.position = "relative";
        root.style.left = `${x}px`;
        root.style.top = `${y}px`;
      },
      [dx, dy],
    );
  }
  const box = await measure();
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
 * @param {{ surface: string, board: string, selector: string, nth?: number, pinWidth?: number, htmlRoot?: string, browser?: import("playwright").Browser }} args
 *   htmlRoot defaults to "ui-refs/html", resolved from the repo root.
 *   pinWidth (px) is for a board element whose width depends on a sibling's text, such as a search box that fills the
 *   space its toggle leaves: that text is a different width on each platform, so the box is too. After the board
 *   loads and before the crop, the matched element gets `flex: none` and a width that makes its outer (border-box)
 *   width <pinWidth>px (in this throwaway page only; the board file is not touched), so the crop has the width the
 *   story declares. The element keeps its own box-sizing: forcing border-box on a content-box element with a fixed
 *   height (the boards draw most of their boxes that way) would shrink its height by the padding and border.
 *   browser: a running Chromium to crop in (a Playwright test's `browser` fixture). Without it every call launches and
 *   closes its own Chromium, which costs about a third of a crop. Either way the crop runs in a context and page made
 *   for this one call, so one crop cannot leak into the next and the pixels are the same.
 * @returns {Promise<Buffer>}
 */
export async function cropRef({ surface, board, selector, nth = 0, pinWidth, htmlRoot = "ui-refs/html", browser: shared }) {
  const file = path.resolve(repoRoot, htmlRoot, surface, `${board}.html`);
  const browser = shared ?? (await chromium.launch());
  let context;
  try {
    context = await browser.newContext({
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
    const target = page.locator(selector).nth(nth);
    if (pinWidth !== undefined) {
      await target.evaluate((el, width) => {
        const style = getComputedStyle(el);
        const sides = ["padding-left", "padding-right", "border-left-width", "border-right-width"];
        const extra =
          style.boxSizing === "border-box" ? 0 : sides.reduce((sum, name) => sum + Number.parseFloat(style.getPropertyValue(name)), 0);
        el.style.flex = "none";
        el.style.width = `${width - extra}px`;
      }, pinWidth);
    }
    return await snappedScreenshot(page, target);
  } finally {
    // A browser that was passed in belongs to the caller: close only the context made here.
    if (shared) await context?.close();
    else await browser.close();
  }
}
