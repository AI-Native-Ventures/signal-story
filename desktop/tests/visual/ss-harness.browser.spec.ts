// Tests of the screen harness itself: how the copy check reads a screen and how tall the page is when a screen is
// drawn. They render fixture screens (src/ss/harness/fixture-screens.tsx) from the real harness page against fixture
// boards (tests/visual/fixtures/ss-harness/), so a screen is never needed to prove a harness rule.
import path from "node:path";
import { expect, test } from "@playwright/test";
import { copyDiff, describeCopyDiff } from "../../scripts/ss-copy.mjs";
import { readBoard, screenViewport, visibleCopy } from "./ss-screen-checks.ts";

const fixtures = path.resolve(import.meta.dirname, "fixtures/ss-harness");

test.describe("copy check ignores visually hidden text", () => {
  test("a library Notice (tone attention) passes against a board without its hidden lead word", async ({
    page,
    browser,
  }) => {
    const board = await readBoard(browser, {
      surface: "admin",
      board: "NoticeAttention",
      file: path.join(fixtures, "NoticeAttention.html"),
      selector: "body > div",
    });
    await page.setViewportSize(screenViewport("admin", board.height));
    await page.goto("/ss-harness.html?screen=fixture/NoticeAttention");
    const screen = page.locator("[data-screen]");
    await screen.waitFor();

    // The fixture is only meaningful if the library really draws the hidden word.
    const lead = await page.locator(".ss-notice__lead").innerText();
    expect(lead.trim()).not.toBe("");
    expect(await screen.evaluate(visibleCopy, false)).toContain(lead);

    const copy = await screen.evaluate(visibleCopy, true);
    expect(describeCopyDiff(copyDiff(board.copy, copy))).toBe("");
    // The page is left as it was: the hidden word is still there for a screen reader.
    expect(await page.locator(".ss-notice__lead").innerText()).toBe(lead);
  });

  test("any sr-only pattern is found from computed style, and visible text is kept", async ({
    page,
  }) => {
    await page.setContent(`
      <style>
        .clipPath { position: absolute; width: 1px; height: 1px; clip-path: inset(50%); overflow: hidden; }
        .clipRect { position: fixed; width: 1px; height: 1px; clip: rect(0 0 0 0); }
        .small { position: absolute; width: 0.0625rem; height: 0.0625rem; overflow: hidden; white-space: nowrap; }
        .badge { position: absolute; width: 40px; height: 20px; overflow: hidden; }
      </style>
      <div id="root">
        Shown
        <span class="clipPath">hidden one</span>
        <span class="clipRect">hidden two</span>
        <span class="small" style="display: block">hidden three</span>
        <span class="badge">badge</span>
        <input placeholder="Email" />
      </div>`);
    const root = page.locator("#root");
    const text = await root.evaluate(visibleCopy, true);
    expect(text).toContain("Shown");
    expect(text).toContain("badge");
    expect(text).toContain("Email");
    expect(text).not.toContain("hidden");
    // Without the option nothing is left out (the board side is read unchanged).
    expect(await root.evaluate(visibleCopy, false)).toContain("hidden one");
    // The inline style of a hidden element is restored.
    const inlineDisplay = (selector: string) =>
      page
        .locator(selector)
        .evaluate((el) => (el as HTMLElement).style.display);
    expect(await inlineDisplay(".small")).toBe("block");
    expect(await inlineDisplay(".clipPath")).toBe("");
  });
});

test.describe("the page is as high as the board", () => {
  test("an 880 high board passes the size check with a 100vh frame", async ({
    page,
    browser,
  }) => {
    const board = await readBoard(browser, {
      surface: "admin",
      board: "Height880",
      file: path.join(fixtures, "Height880.html"),
      selector: "body > div",
    });
    expect(board).toMatchObject({ width: 1440, height: 880 });

    await page.setViewportSize(screenViewport("admin", board.height));
    await page.goto("/ss-harness.html?screen=fixture/FullHeightFrame");
    const frame = page.locator("[data-screen] > *").first();
    await frame.waitFor();
    const box = await frame.boundingBox();
    expect(box?.height).toBe(board.height);
    expect(box?.width).toBe(board.width);
  });

  test("phone boards keep their width and take the board's height", () => {
    expect(screenViewport("client", 1000)).toEqual({
      width: 390,
      height: 1000,
    });
    expect(screenViewport("entrepreneur", 700)).toEqual({
      width: 390,
      height: 700,
    });
  });
});
