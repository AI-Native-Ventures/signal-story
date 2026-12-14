// Tests of the screen harness itself: how the copy check reads a screen and how tall the page is when a screen is
// drawn. They render fixture screens (src/ss/harness/fixture-screens.tsx) from the real harness page against fixture
// boards (tests/visual/fixtures/ss-harness/), so a screen is never needed to prove a harness rule.
import path from "node:path";
import { pathToFileURL } from "node:url";
import { expect, test } from "@playwright/test";
import { comparePng } from "../../../tools/pixel/compare.mjs";
import { snappedScreenshot } from "../../../tools/pixel/crop-ref.mjs";
import { copyDiff, describeCopyDiff } from "../../../tools/pixel/ss-copy.mjs";
import {
  readBoard,
  screenViewport,
  visibleCopy,
} from "../../../tools/pixel/ss-screen-checks.ts";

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
        .clipRect { position: fixed; width: 1px; height: 1px; overflow: hidden; clip: rect(0, 0, 0, 0); }
        .small { position: absolute; width: 0.0625rem; height: 0.0625rem; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
        .badge { position: absolute; width: 40px; height: 20px; overflow: hidden; }
      </style>
      <div id="root">
        Shown
        <span class="clipPath">hidden one</span>
        <span class="clipRect">hidden two</span>
        <span class="small" style="visibility: visible">hidden three</span>
        <span class="badge">badge</span>
        <input placeholder="Email" />
        <span class="clipPath"><input placeholder="Secret" /></span>
      </div>`);
    const root = page.locator("#root");
    const text = await root.evaluate(visibleCopy, true);
    expect(text).toContain("Shown");
    expect(text).toContain("badge");
    expect(text).toContain("Email");
    expect(text).not.toContain("hidden");
    // A field inside a hidden element is hidden with it.
    expect(text).not.toContain("Secret");
    // Without the option nothing is left out (the board side is read unchanged).
    expect(await root.evaluate(visibleCopy, false)).toContain("hidden one");
    // The inline style of a hidden element is restored.
    const inlineVisibility = (selector: string) =>
      page
        .locator(selector)
        .first()
        .evaluate((el) => (el as HTMLElement).style.visibility);
    expect(await inlineVisibility(".small")).toBe("visible");
    expect(await inlineVisibility(".clipPath")).toBe("");
  });

  test("visible words are never dropped, even in a 1px box or beside hidden words", async ({
    page,
  }) => {
    await page.setContent(`
      <style>
        .srOnly { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
        /* 1px, but nothing is clipped away: overflow stays visible and the clip is a huge window. */
        .bigClip { position: absolute; width: 1px; height: 1px; overflow: visible; clip: rect(-999px, 999px, 999px, -999px); }
        /* a fixed child escapes the clip of its 1px wrapper and sits in the viewport */
        .escape { position: fixed; top: 100px; left: 100px; white-space: nowrap; }
        .offscreen { position: fixed; top: 100px; left: -5000px; white-space: nowrap; }
      </style>
      <div id="root">
        Shown
        <span class="bigClip">CLIPVISIBLE</span>
        <span class="srOnly">
          SRWORD
          <span class="escape">FIXEDCHILD</span>
          <span class="offscreen">OFFSCREEN</span>
        </span>
      </div>`);
    const root = page.locator("#root");
    // The words really are on screen: a person reads them.
    await expect(page.locator(".escape")).toBeVisible();
    const text = await root.evaluate(visibleCopy, true);
    expect(text).toContain("Shown");
    expect(text).toContain("CLIPVISIBLE");
    expect(text).toContain("FIXEDCHILD");
    // The words only a screen reader gets are still left out.
    expect(text).not.toContain("SRWORD");
    expect(text).not.toContain("OFFSCREEN");
  });

  test("a field's words read where the field sits: the value wins over the placeholder, and nothing is left behind", async ({
    page,
  }) => {
    await page.setContent(
      `<div id="root">Before <input value="Middle" placeholder="Ignored"> After <input placeholder="Last"></div>`,
    );
    const root = page.locator("#root");
    const text = await root.evaluate(visibleCopy, true);
    expect(text.replace(/\s+/g, " ")).toContain("Before Middle After Last");
    expect(text).not.toContain("Ignored");
    // The inserted words are only for the read: the page itself is unchanged.
    expect(await root.evaluate((el) => el.textContent ?? "")).not.toContain(
      "Middle",
    );
  });

  test("a throw while inserting a field removes the nodes already inserted", async ({
    page,
  }) => {
    await page.setContent(
      `<div id="root"><span id="p1"><input value="ONE"></span><span id="p2"><input value="TWO"></span></div>`,
    );
    await page.locator("#p2").evaluate((el) => {
      Object.defineProperty(el, "insertBefore", {
        value: () => {
          throw new Error("insert failed");
        },
      });
    });
    await expect(
      page.locator("#root").evaluate(visibleCopy, true),
    ).rejects.toThrow("insert failed");
    expect(
      await page.locator("#root").evaluate((el) => el.textContent ?? ""),
    ).not.toContain("ONE");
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

  test("the size check still fails when the content is taller than the board", async ({
    page,
    browser,
  }) => {
    const board = await readBoard(browser, {
      surface: "admin",
      board: "Height880",
      file: path.join(fixtures, "Height880.html"),
      selector: "body > div",
    });
    const boardPage = await browser.newPage({
      viewport: { width: 1440, height: 900 },
      deviceScaleFactor: 1,
    });
    let boardPng: Buffer;
    try {
      await boardPage.goto(
        pathToFileURL(path.join(fixtures, "Height880.html")).href,
      );
      boardPng = await snappedScreenshot(
        boardPage,
        boardPage.locator("body > div").first(),
      );
    } finally {
      await boardPage.close();
    }

    const shoot = async (key: string) => {
      await page.setViewportSize(screenViewport("admin", board.height));
      await page.goto(`/ss-harness.html?screen=${key}`);
      const frame = page.locator("[data-screen] > *").first();
      await frame.waitFor();
      return snappedScreenshot(page, frame);
    };
    // The frame fills the board: whatever the pixels say, the size is right.
    const same = comparePng(boardPng, await shoot("fixture/FullHeightFrame"), {
      maxRatio: 1,
    });
    expect(same.reason).not.toBe("size");
    // Content that does not fit the board makes the frame taller than it: that is a size failure.
    const tall = comparePng(boardPng, await shoot("fixture/TallContent"), {
      maxRatio: 1,
    });
    expect(tall).toMatchObject({ pass: false, reason: "size" });
    expect(tall.actualSize?.height).toBeGreaterThan(board.height);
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

test.describe("a screen that throws while rendering fails fast with the reason", () => {
  test("a missing t() key shows [data-screen-error] naming the key, not an empty page", async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/ss-harness.html?screen=fixture/MissingKey");
    // Short timeout on purpose: the error must be on the page at once, not after the check's own timeout.
    await page.locator("[data-screen-error]").waitFor({ timeout: 5000 });
    const message = await page.locator("[data-screen-error]").innerText();
    expect(message).toContain(
      "missing translation: admin.fixture.not-a-real-key",
    );
    expect(message).toContain("fixture/MissingKey");
    expect(await page.locator("[data-screen]").count()).toBe(0);
  });
});
