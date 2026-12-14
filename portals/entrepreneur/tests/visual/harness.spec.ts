// The pixel harness checks itself, in the entrepreneur portal's own Chromium and Vite server, at 390 wide.
//
// Reference: tests/visual/fixtures/entrepreneur/Frame.html, a static board. Screens under test: the harness page drawing
// fixture/Frame (the same numbers as the board) and fixture/FrameMoved (its button 2px to the right), both from
// harness/fixture-screens.tsx. The compare is the real one (tools/pixel/compare.mjs at the screens' 0.1%), the crop is the
// real one (tools/pixel/crop-ref.mjs, the same Chromium for both sides).
//   - a screen against its own board differs by 0 pixels;
//   - one button moved 2px fails and writes a diff image.
import { existsSync, mkdirSync, readFileSync, rmSync } from "node:fs";
import path from "node:path";
import { expect, test } from "@playwright/test";
import { comparePng } from "../../../../tools/pixel/compare.mjs";
import { cropRef, snappedScreenshot } from "../../../../tools/pixel/crop-ref.mjs";
import { limitFor } from "../../../../tools/pixel/ss-limits.mjs";
import { boardViewport } from "../../../../tools/pixel/ss-screen-checks.ts";

const repoRoot = path.resolve(import.meta.dirname, "../../../..");
const BOARDS = path.relative(repoRoot, path.resolve(import.meta.dirname, "fixtures"));
const diffDir = path.resolve(import.meta.dirname, "../../test-results/harness-self-test");

/** The pixel limit every real screen gets (0.1%), taken from the same function the screens spec uses. */
const MAX_RATIO = limitFor("entrepreneur/Frame", {}, []);

test.describe("harness self-test", () => {
  test.use({ viewport: boardViewport("entrepreneur"), deviceScaleFactor: 1 });

  async function shoot(page: import("@playwright/test").Page, screen: string) {
    await page.goto(`/harness/?screen=${encodeURIComponent(screen)}`);
    await page.locator("[data-screen], [data-screen-error]").first().waitFor();
    expect(await page.locator("[data-screen-error]").allTextContents()).toEqual([]);
    return snappedScreenshot(page, page.locator("[data-screen] > *").first());
  }

  const reference = (browser: import("@playwright/test").Browser) =>
    cropRef({ surface: "entrepreneur", board: "Frame", selector: "body > div", htmlRoot: BOARDS, browser });

  test("the limit is 0.1% for a screen with no pinned entry", () => {
    expect(MAX_RATIO).toBe(0.001);
  });

  test("a screen against its own board differs by 0 pixels", async ({ page, browser }) => {
    const [ref, actual] = [await reference(browser), await shoot(page, "fixture/Frame")];
    const result = comparePng(ref, actual, { maxRatio: MAX_RATIO });
    expect(result).toMatchObject({ pass: true, diffPixels: 0, width: 390, height: 200 });
  });

  test("one button moved 2px fails and writes a diff image", async ({ page, browser }) => {
    mkdirSync(diffDir, { recursive: true });
    const diffOut = path.join(diffDir, "Frame-moved.png");
    rmSync(diffOut, { force: true });
    const [ref, actual] = [await reference(browser), await shoot(page, "fixture/FrameMoved")];
    const result = comparePng(ref, actual, { maxRatio: MAX_RATIO, diffOut });
    expect(result.pass).toBe(false);
    expect(result).toMatchObject({ reason: "pixels" });
    // Two columns of the 120 x 44 button's height, drawn twice (left and right edge): about 4 x 44 pixels.
    expect(result.diffPixels).toBeGreaterThan(100);
    expect(existsSync(diffOut)).toBe(true);
    // A PNG's size sits in its first header chunk: width at byte 16, height at byte 20.
    const diff = readFileSync(diffOut);
    expect(diff.subarray(1, 4).toString("latin1")).toBe("PNG");
    expect([diff.readUInt32BE(16), diff.readUInt32BE(20)]).toEqual([390, 200]);
  });
});
