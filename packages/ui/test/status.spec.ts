import path from "node:path";
import { pathToFileURL } from "node:url";
import { type Page, expect, test } from "@playwright/test";
import { allStories, assertSingleRoot, blockRemote, viewports } from "./helpers.ts";

// Interaction and semantics tests for the status and progress family (inventory 2.10, 2.11, 2.16). Nothing
// here is clickable, so the tests are about what a screen reader and the page style say. Visual checks for the
// same stories run in visual.spec.ts.

const all = (await allStories()).filter((s) => s.id.startsWith("status-"));
const byId = (id: string) => {
  const story = all.find((s) => s.id === id);
  if (!story) throw new Error(`no story ${id}`);
  return story;
};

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

  test("icon tiles are decoration", async ({ page }) => {
    await open(page, "status-live-row");
    await expect(page.locator(".ss-icon-tile")).toHaveAttribute("aria-hidden", "true");
  });
});

// "Fits us now" and the ring dot have no pixel ref (a photo and an icon sit behind their board crops). Their
// own style is compared with the board's instead.
const boardUrl = (surface: string, board: string) =>
  pathToFileURL(path.resolve(import.meta.dirname, "..", "..", "..", "ui-refs", "html", surface, `${board}.html`)).href;

async function styleOf(page: Page, selector: string, props: string[]): Promise<Record<string, string | number>> {
  return page.locator(selector).first().evaluate((el, names) => {
    const cs = getComputedStyle(el);
    const r = el.getBoundingClientRect();
    return { ...Object.fromEntries(names.map((n) => [n, cs.getPropertyValue(n)])), height: r.height };
  }, props);
}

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
