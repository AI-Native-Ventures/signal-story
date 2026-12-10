import path from "node:path";
import { pathToFileURL } from "node:url";
import { type Page, expect, test } from "@playwright/test";
import { allStories, assertSingleRoot, blockRemote, byIdFrom, everyStory, familySelected, viewports } from "./helpers.ts";

// A run narrowed to other story files (SS_STORY_FILES) has nothing to say about this family.
test.skip(!(await familySelected("status.stories.tsx")), "status.stories.tsx is not in this run");

// Interaction and semantics tests for the status and progress family (inventory 2.10, 2.11, 2.16). Nothing
// here is clickable, so the tests are about what a screen reader and the page style say. Visual checks for the
// same stories run in visual.spec.ts.

const all = (await allStories()).filter((s) => s.id.startsWith("status-"));
const byId = byIdFrom(await everyStory());

async function open(page: Page, id: string) {
  const story = byId(id);
  await page.setViewportSize(viewports[story.surface]);
  const blocked = await blockRemote(page);
  await page.goto(`/#${id}`);
  await page.locator("[data-story]").waitFor();
  await assertSingleRoot(page, id);
  await page.evaluate(() => document.fonts.ready);
  return { root: page.locator("[data-story] > *").first(), blocked };
}

test.describe("status progress bar", () => {
  test("is a progressbar with its value, range and name", async ({ page }) => {
    const { root, blocked } = await open(page, "status-live-progress-partial");
    await expect(root).toHaveAttribute("role", "progressbar");
    await expect(root).toHaveAttribute("aria-valuenow", "42");
    await expect(root).toHaveAttribute("aria-valuemin", "0");
    await expect(root).toHaveAttribute("aria-valuemax", "500");
    await expect(page.getByRole("progressbar", { name: "42 of 500 clients" })).toHaveCount(1);
    const fill = await root.locator("> div").evaluate((el) => (el as HTMLElement).style.width);
    expect(fill).toBe("8.4%");
    expect(blocked).toEqual([]);
  });

  for (const [id, now, width] of [
    ["status-live-progress-empty", "0", "0%"],
    ["status-live-progress-full", "100", "100%"],
    ["status-live-progress-over", "100", "100%"],
    ["status-live-progress-negative", "0", "0%"],
  ] as const) {
    test(`holds the value to its range: ${id}`, async ({ page }) => {
      const { root } = await open(page, id);
      await expect(root).toHaveAttribute("aria-valuenow", now);
      expect(await root.locator("> div").evaluate((el) => (el as HTMLElement).style.width)).toBe(width);
    });
  }

  test("the strong tone and the dark track use the board colours", async ({ page }) => {
    const strong = await open(page, "status-live-progress-strong");
    expect(await strong.root.locator("> div").evaluate((el) => getComputedStyle(el).backgroundColor)).toBe("rgb(194, 80, 10)");
    const dark = await open(page, "status-live-progress-dark");
    expect(await dark.root.evaluate((el) => getComputedStyle(el).backgroundColor)).toBe("rgb(42, 42, 53)");
    expect(await dark.root.evaluate((el) => el.getBoundingClientRect().height)).toBe(8);
  });
});

test.describe("status meaning is not colour only", () => {
  const labels = ["Connected", "Not connected", "Checking", "Needs attention", "Online", "Offline", "Standing by"];

  test("every status badge shows its word", async ({ page }) => {
    await open(page, "status-live-status-all");
    for (const label of labels) await expect(page.getByText(label, { exact: true })).toHaveCount(1);
  });

  test("the checking ring is decoration and the word stays", async ({ page }) => {
    await open(page, "status-admin-badge-checking-default");
    const badge = page.locator("[data-story] > *").first();
    await expect(badge).toHaveText("Checking");
    await expect(badge.locator(".ss-spinner")).toHaveAttribute("aria-hidden", "true");
  });

  test("a labelled dot has a name, an unlabelled dot is hidden", async ({ page }) => {
    await open(page, "status-live-row");
    await expect(page.getByRole("img", { name: "Online", exact: true })).toHaveCount(1);
    const hiddenDots = await page.locator(".ss-dot[aria-hidden='true']").count();
    expect(hiddenDots).toBe(1);
  });

  test("an avatar with a label is named by it, initials alone are plain text", async ({ page }) => {
    await open(page, "status-live-row");
    await expect(page.getByRole("img", { name: "Nandi P." })).toHaveCount(1);
    await expect(page.locator(".ss-avatar", { hasText: "TM" })).not.toHaveAttribute("role", /.*/);
  });

  test("done, alert and current markers say what they are", async ({ page }) => {
    await open(page, "status-live-row");
    // Two ticks are named "Done": the 22 check badge and the done step marker. The 64 one is decoration.
    await expect(page.getByRole("img", { name: "Done" })).toHaveCount(2);
    await expect(page.getByRole("img", { name: "Needs attention" })).toHaveCount(1);
    await expect(page.locator(".ss-step-marker[aria-current='step']")).toHaveText("2");
    await expect(page.locator(".ss-check-badge[aria-hidden='true']")).toHaveCount(1);
  });

  test("an agent portrait is named by the agent, or hidden when the name is written beside it", async ({ page }) => {
    const { blocked } = await open(page, "status-live-row");
    await expect(page.getByRole("img", { name: "Designer", exact: true })).toHaveCount(1);
    await expect(page.locator(".ss-agent-portrait[aria-hidden='true']")).toHaveCount(1);
    // The pictures are the repo's own files, served by the gallery: both loaded, no outside request.
    const loaded = await page.evaluate(() => [...document.images].map((i) => i.complete && i.naturalWidth > 0));
    expect(loaded).toEqual([true, true]);
    expect(blocked).toEqual([]);
  });

  test("icon tiles are decoration", async ({ page }) => {
    await open(page, "status-live-row");
    await expect(page.locator(".ss-icon-tile")).toHaveAttribute("aria-hidden", "true");
  });
});

// The ring dot has no pixel ref (an icon sits behind its board crop). Its own style is compared with the board's.
const boardUrl = (surface: string, board: string) =>
  pathToFileURL(path.resolve(import.meta.dirname, "..", "..", "..", "ui-refs", "html", surface, `${board}.html`)).href;

async function styleOf(page: Page, selector: string, props: string[]): Promise<Record<string, string | number>> {
  return page.locator(selector).first().evaluate((el, names) => {
    const cs = getComputedStyle(el);
    const r = el.getBoundingClientRect();
    return { ...Object.fromEntries(names.map((n) => [n, cs.getPropertyValue(n)])), height: r.height };
  }, props);
}

/**
 * Geometry and colour of one element: the corner radii (resolved to px and clamped as CSS does), padding, border widths,
 * font, fill, text colour and box. A pale fill pair or a radius 8 against 6 is invisible to pixelmatch at threshold 0.1
 * and to the ink check, so this makes the family's core geometry falsifiable.
 */
async function geometry(page: Page, selector: string, nth: number, child = false): Promise<Record<string, string | number>> {
  return page.locator(selector).nth(nth).evaluate((root, wantChild) => {
    const el = wantChild ? (root.firstElementChild as HTMLElement) : (root as HTMLElement);
    const cs = getComputedStyle(el);
    const r = el.getBoundingClientRect();
    const px = (v: string) => (v.endsWith("%") ? (Number.parseFloat(v) / 100) * r.width : Number.parseFloat(v));
    const radius = (corner: string) =>
      Math.round(Math.min(px(cs.getPropertyValue(corner).split(" ")[0] ?? "0"), Math.min(r.width, r.height) / 2) * 100) / 100;
    const out: Record<string, string | number> = {
      "radius-tl": radius("border-top-left-radius"),
      "radius-tr": radius("border-top-right-radius"),
      "radius-br": radius("border-bottom-right-radius"),
      "radius-bl": radius("border-bottom-left-radius"),
      "padding-top": cs.paddingTop,
      "padding-right": cs.paddingRight,
      "padding-bottom": cs.paddingBottom,
      "padding-left": cs.paddingLeft,
      "background-color": cs.backgroundColor,
      "border-top-width": cs.borderTopWidth,
      "border-right-width": cs.borderRightWidth,
      "border-bottom-width": cs.borderBottomWidth,
      "border-left-width": cs.borderLeftWidth,
      width: Math.round(r.width * 100) / 100,
      height: Math.round(r.height * 100) / 100,
    };
    if (Number.parseFloat(cs.borderTopWidth) > 0) out["border-top-color"] = cs.borderTopColor;
    // Text properties only where the element draws text itself: an icon box takes its stroke colour from the svg.
    if (Array.from(el.childNodes).some((n) => n.nodeType === 3 && (n.textContent ?? "").trim() !== "")) {
      out["font-size"] = cs.fontSize;
      out["font-weight"] = cs.fontWeight;
      out.color = cs.color;
    }
    return out;
  }, child);
}

test.describe("status geometry matches the board element each pixel ref crops", () => {
  const withRef = all.filter((s) => s.ref);
  for (const story of withRef) {
    test(`radius, padding, font, fill and colour: ${story.id}`, async ({ page, browser }) => {
      const ref = story.ref;
      if (!ref) throw new Error("no ref");
      // Progress bars: the fill's radius and colour are part of the look. (The training row's ref is the whole row.)
      const fill = story.id.startsWith("status-progress-") && story.id !== "status-progress-success-row";
      const boardPage = await browser.newPage({ viewport: viewports[ref.surface === "admin" ? "admin" : "phone"] });
      await boardPage.goto(boardUrl(ref.surface, ref.board));
      await boardPage.evaluate(() => document.fonts.ready);
      const board = await geometry(boardPage, ref.selector, ref.nth ?? 0);
      const boardFill = fill ? await geometry(boardPage, ref.selector, ref.nth ?? 0, true) : null;
      await boardPage.close();
      await open(page, story.id);
      const mine = await geometry(page, "[data-story] > *", 0);
      expect(mine, "story root against the board element").toEqual(board);
      if (boardFill) {
        expect(await geometry(page, "[data-story] > *", 0, true), "fill against the board's fill").toEqual({
          ...boardFill,
          // The fill's width is a percentage of the track, identical by construction.
        });
      }
    });
  }
});

test.describe("inline badge", () => {
  test("is part of its line: it adds no height, where a plain badge makes the line taller", async ({ page }) => {
    const { root } = await open(page, "status-badge-inline");
    await expect(root).toHaveAttribute("data-inline", "true");
    await expect(root).toHaveText("Held back");
    const heights = await page.evaluate(() => {
      const badge = document.querySelector("[data-story] > *") as HTMLElement;
      const line = document.createElement("div");
      line.style.cssText = "font-size: 15px; width: 400px";
      line.append("Result ", badge);
      document.body.append(line);
      const inline = line.getBoundingClientRect().height;
      badge.removeAttribute("data-inline");
      const box = line.getBoundingClientRect().height;
      return { inline, box };
    });
    // A 15px line of text is under 21px; the plain badge is a 23px box on that line.
    expect(heights.inline).toBeLessThan(21);
    expect(heights.box).toBeGreaterThan(heights.inline);
  });
});

test.describe("status looks with no pixel ref match the board's style", () => {
  test("Fits us now: small badge on white", async ({ page, browser }) => {
    const props = ["padding", "font-size", "font-weight", "border-radius", "background-color", "color"];
    const boardPage = await browser.newPage({ viewport: viewports.admin });
    await boardPage.goto(boardUrl("admin", "Leads"));
    await boardPage.evaluate(() => document.fonts.ready);
    const board = await styleOf(boardPage, 'span:text-is("Fits us now")', props);
    await boardPage.close();
    await open(page, "status-badge-small-on-white");
    const mine = await styleOf(page, "[data-story] > *", props);
    expect(mine).toEqual(board);
  });

  test("unread dot with a ring: 13 box, 2px white ring, accent fill", async ({ page, browser }) => {
    const props = ["width", "height", "border-top-width", "border-top-color", "background-color", "border-radius"];
    const boardPage = await browser.newPage({ viewport: viewports.phone });
    await boardPage.goto(boardUrl("entrepreneur", "AddBiz"));
    const board = await styleOf(boardPage, 'span[style*="position: absolute; top: 9px"]', props);
    await boardPage.close();
    await open(page, "status-dot-unread-ring");
    const mine = await styleOf(page, "[data-story] > *", props);
    // The board rounds the radius with 5px, the dot with 50%: both are a full circle.
    const { "border-radius": _a, ...boardRest } = board;
    const { "border-radius": _b, ...mineRest } = mine;
    expect(mineRest).toEqual(boardRest);
  });
});

test("status family has the seven approved status badges", () => {
  const states = all.filter((s) => s.id.startsWith("status-admin-badge-") && s.id.endsWith("-default"));
  expect(states.map((s) => s.id).sort()).toEqual(
    [
      "connected",
      "not-connected",
      "checking",
      "needs-attention",
      "online",
      "offline",
      "standing-by",
    ]
      .map((n) => `status-admin-badge-${n}-default`)
      .sort(),
  );
  expect(states.every((s) => s.ref !== undefined)).toBe(true);
});
