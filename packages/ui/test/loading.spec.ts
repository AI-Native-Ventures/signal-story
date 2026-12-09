import { type Locator, type Page, expect, test } from "@playwright/test";
import { allStories, assertSingleRoot, blockRemote, byIdFrom, everyStory, viewports } from "./helpers.ts";

// One loop over every story whose id ends in `-loading` (Button, IconButton, RowLink, DropdownTrigger and SearchField, in
// every size and tone). Each loading control is busy for assistive technology, ignores clicks and shows no hover or press,
// and has the box of its non-loading sibling story (`...-default`). Stories drawn from the Component states boards start in
// the loading state; `buttons-loading-*` (buttons.spec.ts) start idle and switch it on with a click.

const loading = (await allStories()).filter((s) => s.id.endsWith("-loading"));
const byId = byIdFrom(await everyStory());

type Calls = { __ssClicks?: Record<string, number>; __ssCalls?: string[] | number };

/** Handler calls so far: the click counters of the buttons stories plus the call logs of the choices and fields stories. */
const handlerCalls = (page: Page) =>
  page.evaluate(() => {
    const w = window as unknown as Calls;
    const clicks = Object.values(w.__ssClicks ?? {}).reduce((a, b) => a + b, 0);
    const calls = Array.isArray(w.__ssCalls) ? w.__ssCalls.length : (w.__ssCalls ?? 0);
    return clicks + calls;
  });

/** What hover and press would change on a control: its fill, border, corner, lift and cursor. */
const look = (el: Locator) =>
  el.evaluate((node) => {
    const c = getComputedStyle(node);
    return {
      background: c.backgroundColor,
      border: `${c.borderTopWidth} ${c.borderTopColor}`,
      radius: c.borderTopLeftRadius,
      transform: c.transform,
      cursor: c.cursor,
    };
  });

async function openStory(page: Page, id: string) {
  const story = byId(id);
  await page.setViewportSize(viewports[story.surface]);
  const blocked = await blockRemote(page);
  await page.goto(`/#${id}`);
  await page.locator("[data-story]").waitFor();
  await assertSingleRoot(page, id);
  await page.evaluate(() => document.fonts.ready);
  return blocked;
}

const box = (page: Page) =>
  page.locator("[data-story] > *").first().evaluate((el) => {
    const r = el.getBoundingClientRect();
    return { width: r.width, height: r.height };
  });

/**
 * A story that starts in the loading state has no measured idle box to pin to, so the CSS pins the box the board draws:
 * whole numbers, where the idle width follows the label text (it varies a little with the platform's font rendering) and the admin button
 * loading cells are drawn 2 px lower than the idle button (40 against 42, the border is not counted). A control that is
 * switched to loading in the page keeps its exact box: buttons.spec.ts checks that for every size and variant
 * (`buttons-loading-*`, to 0.01 px).
 */
const TOKEN_PINNED: Record<string, { width: number; height: number }> = Object.fromEntries([
  ...[
    "buttons-admin-button-primary-loading",
    "buttons-admin-button-secondary-loading",
    "buttons-admin-button-quiet-loading",
    "buttons-admin-button-on-dark-loading",
    "buttons-admin-table-row-action-loading",
  ].map((id) => [id, { width: 3, height: 2.01 }]),
  ["buttons-phone-button-secondary-loading", { width: 3, height: 0.01 }],
  // Board-pinned width: text width differs by under 1px between macOS and Linux font rendering; the toggle story checks the real box exactly.
  ["buttons-phone-button-secondary-56-loading", { width: 1, height: 0.01 }],
]);

test("there are loading stories to check", async () => {
  // Counted over every story: a run narrowed to other story files has none of its own, and that is fine.
  const every = (await everyStory()).filter((s) => s.id.endsWith("-loading"));
  expect(every.length, "stories whose id ends in -loading").toBeGreaterThanOrEqual(20);
});

for (const story of loading) {
  test(`busy, inert and the same box as its idle sibling: ${story.id}`, async ({ page }) => {
    const blocked = await openStory(page, story.id);
    const busy = page.locator("[data-story] [aria-busy='true']").first();
    await expect(busy, "a busy control").toHaveAttribute("aria-busy", "true");

    // A search box shows the ring in its icon place, but the box stays editable: typing is not a click to ignore.
    const tag = await busy.evaluate((el) => el.tagName);
    const pressable = tag === "BUTTON" || tag === "A";
    if (pressable) {
      const before = await handlerCalls(page);
      await busy.click({ force: true });
      await busy.focus();
      await page.keyboard.press("Enter");
      await page.keyboard.press("Space");
      expect(await handlerCalls(page), "a click, Enter and Space while busy reach no handler").toBe(before);

      // No hover or press feedback, and no pointer cursor, while busy.
      await page.mouse.move(viewports[story.surface].width - 2, viewports[story.surface].height - 2);
      const idleLook = await look(busy);
      await busy.hover({ force: true });
      expect(await look(busy), "hover").toEqual(idleLook);
      await page.mouse.down();
      expect(await look(busy), "pressed").toEqual(idleLook);
      await page.mouse.up();
      expect((await look(busy)).cursor, "cursor while busy").not.toBe("pointer");
    } else {
      await expect(busy.locator("input")).toBeEnabled();
    }

    // The box equals the sibling story that is not loading.
    const sibling = byId(story.id.replace(/-loading$/, "-default"));
    const busyBox = await box(page);
    await openStory(page, sibling.id);
    const idleBox = await box(page);
    const tolerance = TOKEN_PINNED[story.id] ?? { width: 0.01, height: 0.01 };
    expect(Math.abs(busyBox.width - idleBox.width), `width ${busyBox.width} against idle ${idleBox.width}`).toBeLessThanOrEqual(tolerance.width);
    expect(Math.abs(busyBox.height - idleBox.height), `height ${busyBox.height} against idle ${idleBox.height}`).toBeLessThanOrEqual(
      tolerance.height,
    );
    expect(blocked).toEqual([]);
  });
}

/** Two animation frames: the ResizeObserver has reported by then. */
const settle = (page: Page) =>
  page.evaluate(() => new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => done()))));

test.describe("measuring", () => {
  test("a control hidden by CSS alone keeps its last real box when loading starts (a hidden box reports 0 x 0)", async ({ page }) => {
    await openStory(page, "buttons-live-hidden-then-load");
    const button = page.locator("#probe-host .ss-button");
    const host = page.locator("#probe-host");
    await settle(page);
    const idle = await button.boundingBox();
    if (!idle) throw new Error("no idle box");
    await host.evaluate((el) => {
      el.style.display = "none";
    });
    await settle(page);
    await page.locator("#probe-start").click();
    await expect(button).toHaveAttribute("aria-busy", "true");
    await host.evaluate((el) => {
      el.style.display = "";
    });
    const busy = await button.boundingBox();
    if (!busy) throw new Error("no busy box");
    expect(busy.width, "the loading width is the idle width, not 0").toBeCloseTo(idle.width, 1);
    expect(busy.height, "the loading height is the idle height, not 0").toBeCloseTo(idle.height, 1);
  });

  test("an href that toggles while idle swaps the element and the new one is observed", async ({ page }) => {
    await openStory(page, "buttons-live-href-toggle");
    const button = page.locator("[data-story] .ss-button");
    await settle(page);
    const before = await button.boundingBox();
    await page.locator("#probe-toggle").click();
    await expect(button).toHaveJSProperty("tagName", "A");
    await settle(page);
    const idle = await button.boundingBox();
    if (!before || !idle) throw new Error("no box");
    expect(idle.width, "the label change makes the link wider, so a stale box would show").toBeGreaterThan(before.width + 20);
    await page.locator("#probe-start").click();
    await expect(button).toHaveAttribute("aria-busy", "true");
    const busy = await button.boundingBox();
    if (!busy) throw new Error("no busy box");
    expect(busy.width, "the loading width is the new element's idle width").toBeCloseTo(idle.width, 1);
    expect(busy.height).toBeCloseTo(idle.height, 1);
  });

  test("an ordinary rerender does not measure the button (no forced layout per render)", async ({ page }) => {
    await openStory(page, "buttons-live-rerender");
    const root = page.locator("[data-story] > *").first();
    await page.evaluate(() => {
      const w = window as unknown as { __ssRects: number };
      w.__ssRects = 0;
      const measure = Element.prototype.getBoundingClientRect;
      Element.prototype.getBoundingClientRect = function (this: Element) {
        if (this.matches(".ss-button")) w.__ssRects += 1;
        return measure.call(this);
      };
    });
    for (let n = 1; n <= 3; n++) {
      // el.click() runs the handler in the page, so Playwright's own hit-target checks do not add measurements.
      await root.evaluate((el) => (el as HTMLElement).click());
      await expect(root).toHaveText(`Saved ${n}`);
    }
    expect(await page.evaluate(() => (window as unknown as { __ssRects: number }).__ssRects)).toBe(0);
  });
});
