import { expect, test } from "@playwright/test";
import type { Page } from "@playwright/test";
import { assertSingleRoot, blockRemote, byIdFrom, everyStory, familySelected, viewports } from "./helpers.ts";

// A run narrowed to other story files (SS_STORY_FILES) has nothing to say about this family.
test.skip(!(await familySelected("frames.stories.tsx")), "frames.stories.tsx is not in this run");

// Interaction and computed-style tests for the frames family (coverage task C3). Visual and focus checks for the
// same stories run in visual.spec.ts and interaction.spec.ts. Only `frames-` stories are used here.

const byId = byIdFrom(await everyStory());

async function open(page: Page, id: string) {
  const story = byId(id);
  await page.setViewportSize(viewports[story.surface]);
  const blocked = await blockRemote(page);
  await page.goto(`/#${id}`);
  await page.locator("[data-story]").waitFor();
  await assertSingleRoot(page, id);
  await page.evaluate(() => document.fonts.ready);
  return { blocked };
}

/** One computed style value of the first element that matches. */
const style = (page: Page, selector: string, prop: string) =>
  page.locator(selector).first().evaluate((el, p) => getComputedStyle(el).getPropertyValue(p), prop);

// ---------------------------------------------------------------------------------------------------------
// Charts: every value is reachable without sight, and the picture is hidden from screen readers.

test.describe("charts", () => {
  test("day bars: a table holds every value, the bars are a picture only", async ({ page }) => {
    const { blocked } = await open(page, "frames-day-bars");
    const summary = "Previews built each day for the last 14 days, between 0 and 7";
    const table = page.getByRole("table", { name: summary });
    await expect(table).toHaveCount(1);
    await expect(table.getByRole("row")).toHaveCount(15);
    await expect(table.getByRole("row", { name: "Day 10 7 previews" })).toHaveCount(1);
    await expect(table.getByRole("row", { name: "Day 7 0 previews" })).toHaveCount(1);
    // Fourteen bars, each hidden from screen readers and each carrying its value as a hover tip.
    const bars = page.locator(".ss-day-bars__bar");
    await expect(bars).toHaveCount(14);
    expect(await bars.evaluateAll((els) => els.every((el) => el.getAttribute("aria-hidden") === "true"))).toBe(true);
    await expect(bars.nth(9)).toHaveAttribute("title", "7 previews");
    expect(blocked).toEqual([]);
  });

  test("month bars: a table holds every month, each bar names its value", async ({ page }) => {
    await open(page, "frames-month-bars");
    const table = page.getByRole("table", { name: /^Money each month for the last 12 months/ });
    await expect(table.getByRole("row")).toHaveCount(13);
    await expect(table.getByRole("row", { name: "Dec 2026 R27,500" })).toHaveCount(1);
    await expect(table.getByRole("row", { name: "Jan 2026 R0" })).toHaveCount(1);
    await expect(page.locator("svg")).toHaveAttribute("aria-hidden", "true");
    const titles = await page.locator(".ss-month-bars__bar title").allTextContents();
    expect(titles).toHaveLength(12);
    expect(titles[11]).toBe("Dec 2026: R27,500");
    expect(titles[6]).toBe("Jul 2026: R2,000");
  });

  test("line chart: a table holds every day, the picture is hidden", async ({ page }) => {
    await open(page, "frames-line-chart");
    const table = page.getByRole("table", { name: /^New monthly revenue added in December/ });
    await expect(table.getByRole("row")).toHaveCount(8);
    await expect(table.getByRole("row", { name: "7 December R5,500 added so far" })).toHaveCount(1);
    await expect(table.getByRole("row", { name: "1 December R500 added so far" })).toHaveCount(1);
    await expect(page.locator("svg")).toHaveAttribute("aria-hidden", "true");
    const titles = await page.locator(".ss-line-chart__hit title").allTextContents();
    expect(titles).toHaveLength(7);
    expect(titles[3]).toBe("4 December: R2,500 added so far");
  });

  test("the hidden table takes no room: the chart is as tall as its picture", async ({ page }) => {
    for (const [id, selector, height] of [
      ["frames-day-bars", ".ss-chart-table", 72],
      ["frames-month-bars", ".ss-chart-table", null],
      ["frames-line-chart", ".ss-chart-table", null],
    ] as const) {
      await open(page, id);
      const box = await page.locator(selector).boundingBox();
      expect(box?.width ?? 0, id).toBeLessThanOrEqual(1);
      expect(box?.height ?? 0, id).toBeLessThanOrEqual(1);
      if (height !== null) {
        const root = await page.locator("[data-story] > *").boundingBox();
        expect(root?.height, id).toBe(height);
      }
    }
  });

  test("colours: bars are the light bar colour, today's bar and the line are the accent", async ({ page }) => {
    await open(page, "frames-day-bars");
    expect(await style(page, ".ss-day-bars__bar", "background-color")).toBe("rgb(242, 179, 140)");
    expect(await style(page, '.ss-day-bars__bar[data-current="true"]', "background-color")).toBe("rgb(194, 80, 10)");
    expect(await page.locator('.ss-day-bars__bar[data-current="true"]').count()).toBe(1);
    await open(page, "frames-month-bars");
    expect(await style(page, '.ss-month-bars__bar[data-state="current"]', "fill")).toBe("rgb(194, 80, 10)");
    expect(await style(page, '.ss-month-bars__bar[data-state="empty"]', "fill")).toBe("rgb(226, 226, 231)");
    await open(page, "frames-line-chart");
    expect(await style(page, ".ss-line-chart__line", "stroke")).toBe("rgb(194, 80, 10)");
    // The dashed guide is a dashed line, not a solid one.
    expect(await style(page, ".ss-line-chart__today", "stroke-dasharray")).toBe("3px, 4px");
  });
});

// ---------------------------------------------------------------------------------------------------------
// Browser frame

declare global {
  interface Window {
    __ssBrowser?: { handBack: number; takeOver: number; pause: number };
  }
}
const counts = (page: Page) => page.evaluate(() => ({ ...(window.__ssBrowser ?? { handBack: 0, takeOver: 0, pause: 0 }) }));

test.describe("browser frame", () => {
  test("the frame is a named group; the dots are decoration", async ({ page }) => {
    await open(page, "frames-browser-frame-handoff");
    await expect(page.getByRole("group", { name: "Agent browser" })).toHaveCount(1);
    await expect(page.locator(".ss-browser-strip__dots")).toHaveAttribute("aria-hidden", "true");
    await expect(page.locator(".ss-browser-strip__url")).toHaveText("accounts.google.com");
  });

  test("the dark banner says it in words and holds a real button that works with the pointer and the keyboard", async ({
    page,
  }) => {
    await open(page, "frames-browser-frame-handoff");
    await expect(page.getByRole("status")).toHaveText("Your turn. Success has stepped away from this tab.");
    const button = page.getByRole("button", { name: "Hand back to Success" });
    await expect(button).toHaveCount(1);
    await button.click();
    expect((await counts(page)).handBack).toBe(1);
    await button.focus();
    await page.keyboard.press("Enter");
    await page.keyboard.press("Space");
    expect((await counts(page)).handBack).toBe(3);
  });

  test("the attention banner holds two real buttons, reached by Tab in reading order", async ({ page }) => {
    await open(page, "frames-browser-frame-attention");
    await expect(page.getByRole("status")).toHaveText("Publisher is driving. It has stopped at a button.");
    await page.keyboard.press("Tab");
    await expect(page.getByRole("button", { name: "Take over" })).toBeFocused();
    await page.keyboard.press("Enter");
    await page.keyboard.press("Tab");
    await expect(page.getByRole("button", { name: "Pause" })).toBeFocused();
    await page.keyboard.press("Space");
    await page.getByRole("button", { name: "Take over" }).click();
    expect(await counts(page)).toMatchObject({ takeOver: 2, pause: 1 });
  });

  test("frame and strip: 14 radius clipping the strip, hairline border, 30 high address pill", async ({ page }) => {
    await open(page, "frames-browser-frame-handoff");
    expect(await style(page, ".ss-browser-frame", "border-top-left-radius")).toBe("14px");
    expect(await style(page, ".ss-browser-frame", "overflow")).toBe("hidden");
    expect(await style(page, ".ss-browser-frame", "border-top-width")).toBe("1px");
    expect(await style(page, ".ss-browser-strip", "background-color")).toBe("rgb(244, 244, 246)");
    const url = await page.locator(".ss-browser-strip__url").evaluate((el) => {
      const s = getComputedStyle(el);
      return { height: s.height, radius: s.borderTopLeftRadius, border: s.borderTopWidth };
    });
    expect(url).toEqual({ height: "30px", radius: "8px", border: "1px" });
    const dot = await page.locator(".ss-browser-strip__dots > span").first().boundingBox();
    expect(dot).toMatchObject({ width: 10, height: 10 });
  });

  test("agent target: a 3px accent ring, 3px off the control, and it takes no room", async ({ page }) => {
    await open(page, "frames-browser-page-planner");
    const ring = await page.locator(".ss-agent-target").evaluate((el) => {
      const s = getComputedStyle(el);
      return {
        width: s.outlineWidth,
        style: s.outlineStyle,
        color: s.outlineColor,
        offset: s.outlineOffset,
        radius: s.borderTopLeftRadius,
      };
    });
    expect(ring).toEqual({ width: "3px", style: "solid", color: "rgb(255, 103, 9)", offset: "3px", radius: "10px" });
    // The ring wraps the control exactly: same box as the control inside it.
    const wrapper = await page.locator(".ss-agent-target").boundingBox();
    const control = await page.locator(".ss-agent-target > *").boundingBox();
    expect(wrapper).toEqual(control);
  });

  test("post preview cards: a 2px accent outline, radius 10", async ({ page }) => {
    await open(page, "frames-browser-page-planner");
    const cards = page.locator(".ss-post-preview");
    await expect(cards).toHaveCount(3);
    const card = await cards.first().evaluate((el) => {
      const s = getComputedStyle(el);
      return { width: s.borderTopWidth, style: s.borderTopStyle, color: s.borderTopColor, radius: s.borderTopLeftRadius };
    });
    expect(card).toEqual({ width: "2px", style: "solid", color: "rgb(255, 103, 9)", radius: "10px" });
  });
});

// ---------------------------------------------------------------------------------------------------------
// Coach mark. The live story has `#before`, `#opener` and `#after` on the page behind it.

declare global {
  interface Window {
    __ssCoach?: { skipped: number; next: number };
  }
}
const coachCounts = (page: Page) => page.evaluate(() => ({ ...(window.__ssCoach ?? { skipped: 0, next: 0 }) }));
const activeId = (page: Page) => page.evaluate(() => document.activeElement?.id ?? "");
const insideDialog = (page: Page) => page.evaluate(() => !!document.activeElement?.closest('[role="dialog"]'));
const LIVE = "frames-coach-live";

test.describe("coach mark", () => {
  test("is a labelled modal dialog with its step count, and not there while closed", async ({ page }) => {
    await open(page, LIVE);
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await page.locator("#opener").click();
    const dialog = page.getByRole("dialog", { name: "Start at the top" });
    await expect(dialog).toBeVisible();
    await expect(dialog).toHaveAttribute("aria-modal", "true");
    await expect(dialog.locator(".ss-coach__step")).toHaveText("1 of 4");
    // The arrow is decoration.
    await expect(dialog.locator(".ss-coach__arrow")).toHaveAttribute("aria-hidden", "true");
  });

  test("focus moves in on open, Escape skips, focus returns to the opener", async ({ page }) => {
    await open(page, LIVE);
    await page.locator("#opener").focus();
    await page.keyboard.press("Enter");
    await expect(page.getByRole("dialog")).toBeVisible();
    expect(await insideDialog(page), "focus is inside the card").toBe(true);
    await expect(page.getByRole("button", { name: "Skip" })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog")).toHaveCount(0);
    expect(await activeId(page), "focus is back on the opener").toBe("opener");
    expect(await coachCounts(page)).toEqual({ skipped: 1, next: 0 });
  });

  test("Skip closes it and focus returns to the opener", async ({ page }) => {
    await open(page, LIVE);
    await page.locator("#opener").click();
    await page.getByRole("button", { name: "Skip" }).click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    expect(await activeId(page)).toBe("opener");
    expect(await coachCounts(page)).toEqual({ skipped: 1, next: 0 });
  });

  test("the page behind is inert: not reachable by Tab, pointer or screen reader", async ({ page }) => {
    await open(page, LIVE);
    await page.locator("#opener").click();
    await expect(page.getByRole("dialog")).toBeVisible();
    const inert = await page.evaluate(() =>
      ["before", "opener", "after"].map((n) => !!document.getElementById(n)?.closest("[inert]")),
    );
    expect(inert).toEqual([true, true, true]);
    for (let i = 0; i < 6; i++) {
      await page.keyboard.press("Tab");
      expect(await insideDialog(page), `after Tab ${i + 1}`).toBe(true);
    }
    for (let i = 0; i < 6; i++) {
      await page.keyboard.press("Shift+Tab");
      expect(await insideDialog(page), `after Shift+Tab ${i + 1}`).toBe(true);
    }
    await expect(page.getByRole("button", { name: "Before" })).toHaveCount(0);
  });

  test("the page is usable again after it closes", async ({ page }) => {
    await open(page, LIVE);
    await page.locator("#opener").click();
    await page.keyboard.press("Escape");
    const inert = await page.evaluate(() =>
      ["before", "opener", "after"].map((n) => !!document.getElementById(n)?.closest("[inert]")),
    );
    expect(inert).toEqual([false, false, false]);
    await page.locator("#opener").click();
    await expect(page.getByRole("dialog")).toBeVisible();
  });

  test("Next goes through the steps and the last one says Done and ends the tour", async ({ page }) => {
    await open(page, LIVE);
    await page.locator("#opener").click();
    for (const step of ["2 of 4", "3 of 4", "4 of 4"]) {
      await page.getByRole("button", { name: "Next" }).click();
      await expect(page.locator(".ss-coach__step")).toHaveText(step);
    }
    await expect(page.getByRole("button", { name: "Next" })).toHaveCount(0);
    await page.getByRole("button", { name: "Done" }).click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
    expect(await coachCounts(page)).toEqual({ skipped: 0, next: 4 });
    expect(await activeId(page)).toBe("opener");
  });

  test("a press on the cover does nothing and focus stays in the card, not on the body", async ({ page }) => {
    await open(page, LIVE);
    await page.locator("#opener").click();
    await expect(page.getByRole("button", { name: "Skip" })).toBeFocused();
    await page.mouse.click(2, 600);
    await expect(page.getByRole("dialog")).toBeVisible();
    expect(await coachCounts(page)).toEqual({ skipped: 0, next: 0 });
    // The press must not pull focus to the body (Modal guards the same).
    await expect(page.getByRole("button", { name: "Skip" })).toBeFocused();
    expect(await insideDialog(page), "focus is still inside the card").toBe(true);
  });

  test("the dialog's description is the step count and the words, so the open announcement has them", async ({
    page,
  }) => {
    await open(page, LIVE);
    await page.locator("#opener").click();
    const dialog = page.getByRole("dialog", { name: "Start at the top" });
    // The accessible description is computed from aria-describedby: step first, then the words.
    await expect(dialog).toHaveAccessibleDescription(
      "1 of 4 The business that has waited longest for a person is first. Tap it to see what to say.",
    );
    // After Next the description follows the new step.
    await page.getByRole("button", { name: "Next" }).click();
    await expect(dialog).toHaveAccessibleDescription(/^2 of 4 /);
  });

  test("a step change is announced: the changing text sits in a polite, atomic live region", async ({ page }) => {
    await open(page, LIVE);
    await page.locator("#opener").click();
    const live = page.locator('.ss-coach [aria-live="polite"]');
    await expect(live).toHaveCount(1);
    await expect(live).toHaveAttribute("aria-atomic", "true");
    // The region holds the step, the title and the words, so one change reads all three.
    await expect(live.locator(".ss-coach__step")).toHaveCount(1);
    await expect(live.getByRole("heading", { name: "Start at the top" })).toHaveCount(1);
    await expect(live.locator(".ss-coach__text")).toHaveCount(1);
    const before = await live.textContent();
    expect(before).toContain("1 of 4");
    await page.getByRole("button", { name: "Next" }).click();
    // Same region element, new text: that change is what a screen reader speaks.
    await expect(live).toHaveCount(1);
    await expect(live).toContainText("2 of 4");
    expect(await live.textContent()).not.toBe(before);
    // The buttons are outside the region: pressing Next must not make it read its own button.
    await expect(live.getByRole("button")).toHaveCount(0);
  });

  test("the cover is the phone scrim and starts where it is told, the card sits inside it", async ({ page }) => {
    await open(page, LIVE);
    await page.locator("#opener").click();
    const layer = page.locator(".ss-coach-layer");
    expect(await style(page, ".ss-coach-layer", "background-color")).toBe("rgba(11, 11, 14, 0.62)");
    const box = await layer.boundingBox();
    expect(box).toMatchObject({ x: 0, y: 152, width: 390 });
    const card = await page.getByRole("dialog").boundingBox();
    // 16 down and 20 in from the cover's edge, as on the board.
    expect(card).toMatchObject({ x: 20, y: 152 + 16, width: 350 });
  });

  test("the card: white, radius 16, padded 18; the arrow is a 16 square, turned 45 degrees, 8 above and 32 in", async ({
    page,
  }) => {
    await open(page, "frames-coach-card");
    expect(await style(page, ".ss-coach", "background-color")).toBe("rgb(255, 255, 255)");
    expect(await style(page, ".ss-coach", "border-top-left-radius")).toBe("16px");
    expect(await style(page, ".ss-coach", "padding")).toBe("18px");
    const arrow = await page.locator(".ss-coach__arrow").evaluate((el) => {
      const s = getComputedStyle(el);
      return {
        position: s.position,
        width: s.width,
        height: s.height,
        top: s.top,
        left: s.left,
        background: s.backgroundColor,
        transform: s.transform,
      };
    });
    const c = Math.SQRT1_2;
    expect({ ...arrow, transform: undefined }).toEqual({
      position: "absolute",
      width: "16px",
      height: "16px",
      top: "-8px",
      left: "32px",
      background: "rgb(255, 255, 255)",
      transform: undefined,
    });
    const m = arrow.transform.match(/matrix\(([^)]*)\)/)?.[1]?.split(",").map(Number) ?? [];
    expect(m[0]).toBeCloseTo(c, 3);
    expect(m[1]).toBeCloseTo(c, 3);
  });

  test("Skip and Next are real buttons with the Task 10 sizes", async ({ page }) => {
    await open(page, "frames-coach-card");
    const skip = await page.getByRole("button", { name: "Skip" }).evaluate((el) => {
      const s = getComputedStyle(el);
      return { size: el.getAttribute("data-size"), height: s.height, radius: s.borderTopLeftRadius };
    });
    const next = await page.getByRole("button", { name: "Next" }).evaluate((el) => {
      const s = getComputedStyle(el);
      return { size: el.getAttribute("data-size"), height: s.height, radius: s.borderTopLeftRadius };
    });
    expect(skip).toEqual({ size: "phone-56", height: "56px", radius: "14px" });
    expect(next).toEqual({ size: "phone-56", height: "56px", radius: "14px" });
  });
});

// ---------------------------------------------------------------------------------------------------------
// WhatsApp mock: an illustration, one image with one text alternative.

test.describe("whatsapp mock", () => {
  test("is one image with one text alternative, and nothing inside it is read or focusable", async ({ page }) => {
    await open(page, "frames-whatsapp-mock");
    const mock = page.getByRole("img", { name: /^A WhatsApp message from Signal Story/ });
    await expect(mock).toHaveCount(1);
    await expect(mock).toHaveAttribute("aria-label", /Open my messages/);
    // Nothing in the mock can take focus: no link, button or tab stop.
    const focusable = await page
      .locator(".ss-wa")
      .evaluate((el) => el.querySelectorAll('a, button, input, select, textarea, [tabindex]').length);
    expect(focusable).toBe(0);
    await page.keyboard.press("Tab");
    expect(await page.evaluate(() => document.activeElement === document.body)).toBe(true);
  });

  test("a bubble picture is a named image across the top; the time and the link follow the words", async ({ page }) => {
    await open(page, "frames-whatsapp-bubble-picture");
    const picture = page.getByRole("img", { name: "A picture of the new Kasi Coals website" });
    await expect(picture).toHaveCount(1);
    expect(await picture.evaluate((el) => (el as HTMLImageElement).complete && (el as HTMLImageElement).naturalWidth > 0)).toBe(true);
    const look = await picture.evaluate((el) => {
      const s = getComputedStyle(el);
      const r = el.getBoundingClientRect();
      const bubble = el.parentElement?.getBoundingClientRect();
      return { height: r.height, radius: s.borderTopLeftRadius, fit: s.objectFit, position: s.objectPosition, fills: r.width === (bubble?.width ?? 0) - 24 };
    });
    expect(look).toEqual({ height: 150, radius: "10px", fit: "cover", position: "50% 0%", fills: true });
    // Order in the bubble: picture, words, time, link.
    const order = await page
      .locator(".ss-wa-bubble")
      .evaluate((el) => [...el.children].map((c) => c.className.replace("ss-wa-bubble__", "")));
    expect(order).toEqual(["picture", "text", "time", "action"]);
    // A sent bubble never draws a picture.
    await open(page, "frames-whatsapp-bubble-me");
    await expect(page.locator(".ss-wa-bubble__picture")).toHaveCount(0);
  });

  test("colours come from WhatsApp's own: green header, wallpaper, white and green bubbles", async ({ page }) => {
    await open(page, "frames-whatsapp-mock");
    expect(await style(page, ".ss-wa__header", "background-color")).toBe("rgb(7, 94, 84)");
    expect(await style(page, ".ss-wa__wallpaper", "background-color")).toBe("rgb(236, 229, 221)");
    expect(await style(page, '.ss-wa-bubble[data-from="them"]', "background-color")).toBe("rgb(255, 255, 255)");
    expect(await style(page, ".ss-wa-bubble__action", "color")).toBe("rgb(11, 107, 203)");
    await open(page, "frames-whatsapp-bubble-me");
    expect(await style(page, ".ss-wa-bubble", "background-color")).toBe("rgb(221, 243, 211)");
  });

  test("bubble shadow and corners: the received bubble is square at top left, the sent one at top right", async ({
    page,
  }) => {
    await open(page, "frames-whatsapp-bubble-them");
    const them = await page.locator(".ss-wa-bubble").evaluate((el) => {
      const s = getComputedStyle(el);
      return [s.borderTopLeftRadius, s.borderTopRightRadius, s.borderBottomRightRadius, s.borderBottomLeftRadius, s.boxShadow];
    });
    expect(them).toEqual(["4px", "12px", "12px", "12px", "rgba(11, 11, 14, 0.12) 0px 1px 1px 0px"]);
    await open(page, "frames-whatsapp-bubble-me");
    const me = await page.locator(".ss-wa-bubble").evaluate((el) => {
      const s = getComputedStyle(el);
      return [s.borderTopLeftRadius, s.borderTopRightRadius, s.borderBottomRightRadius, s.borderBottomLeftRadius];
    });
    expect(me).toEqual(["12px", "4px", "12px", "12px"]);
  });
});
