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
    return await page.locator(selector).nth(nth).screenshot({ animations: "disabled" });
  } finally {
    await browser.close();
  }
}
