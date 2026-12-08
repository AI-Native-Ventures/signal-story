import { type Page, expect, test } from "@playwright/test";
import { assertSingleRoot, blockRemote, byIdFrom, everyStory, familySelected, viewports } from "./helpers.ts";

// A run narrowed to other story files (SS_STORY_FILES) has nothing to say about this family.
test.skip(!(await familySelected("buttons.stories.tsx", "choices.stories.tsx", "status.stories.tsx")), "buttons.stories.tsx is not in this run");

// Coverage C1: controls, marks and media controls. Keyboard, pointer and semantics tests for the month tiles, the pill filters
// with a count, the photo action tiles, the logo choices, the step flow, the swatches and the voice note player. The pixel checks
// for the same stories are in visual.spec.ts.

const byId = byIdFrom(await everyStory());

async function open(page: Page, id: string) {
  const story = byId(id);
  await page.setViewportSize(viewports[story.surface]);
  const blocked = await blockRemote(page);
  await page.goto(`/#${id}`);
  await page.locator("[data-story]").waitFor();
  await assertSingleRoot(page, id);
  await page.evaluate(() => document.fonts.ready);
  return blocked;
}

const clicks = (page: Page) =>
  page.evaluate(() => (window as unknown as { __ssClicks?: Record<string, number> }).__ssClicks ?? {});

test.describe("month tiles", () => {
  test("every month is a link in a list named by the year; the current one is marked", async ({ page }) => {
    const blocked = await open(page, "choices-month-grid-current-year");
    const list = page.getByRole("list", { name: "2026" });
    await expect(list.getByRole("link")).toHaveCount(12);
    const dec = list.getByRole("link", { name: "Dec" });
    await expect(dec).toHaveAttribute("aria-current", "date");
    await expect(list.getByRole("link", { name: "Jan" })).not.toHaveAttribute("aria-current", /.*/);
    await expect(dec).toHaveAttribute("href", "#Dec");
    expect(blocked).toEqual([]);
  });

  test("unavailable months are dimmed links that Tab can reach and nothing can follow", async ({ page }) => {
    await open(page, "choices-month-grid-joined-year");
    const list = page.getByRole("list", { name: "2025" });
    const jan = list.getByText("Jan", { exact: true });
    // A link for assistive technology (role, tabindex 0) that is disabled and has no href to follow.
    await expect(jan).toHaveAttribute("role", "link");
    await expect(jan).toHaveAttribute("aria-disabled", "true");
    await expect(jan).toHaveAttribute("tabindex", "0");
    expect(await jan.getAttribute("href")).toBeNull();
    const before = page.url();
    // Tab visits every month in order, the eight unavailable ones included, so a screen reader user finds them.
    for (const label of ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]) {
      await page.keyboard.press("Tab");
      await expect(page.locator(":focus")).toHaveText(label);
    }
    // A click and Enter on a dimmed month do nothing.
    await jan.click({ force: true });
    await jan.focus();
    await page.keyboard.press("Enter");
    expect(page.url()).toBe(before);
  });

  test("Enter follows the focused month", async ({ page }) => {
    await open(page, "choices-month-grid-current-year");
    await page.getByRole("link", { name: "Mar" }).focus();
    await page.keyboard.press("Enter");
    await expect.poll(() => page.url()).toContain("#Mar");
  });

  test("the three looks keep the board sizes and colours", async ({ page }) => {
    await open(page, "choices-month-grid-current-year");
    const style = (label: string) =>
      page.getByRole("link", { name: label }).evaluate((el) => {
        const cs = getComputedStyle(el);
        return {
          height: el.getBoundingClientRect().height,
          radius: cs.borderTopLeftRadius,
          background: cs.backgroundColor,
          size: cs.fontSize,
          weight: cs.fontWeight,
          border: cs.borderTopWidth,
        };
      });
    // Default: 48 high plus the 1.5px hairline (drawn as 1px each side at scale 1), radius 12, 15/700.
    expect(await style("Jan")).toEqual({
      height: 50,
      radius: "12px",
      background: "rgb(255, 255, 255)",
      size: "15px",
      weight: "700",
      border: "1px",
    });
    // Selected: 56 high, radius 14, accent fill, 17/700, no border.
    expect(await style("Dec")).toEqual({
      height: 56,
      radius: "14px",
      background: "rgb(255, 103, 9)",
      size: "17px",
      weight: "700",
      border: "0px",
    });
    await open(page, "choices-month-grid-joined-year");
    const jan = await page.getByText("Jan", { exact: true }).evaluate((el) => {
      const cs = getComputedStyle(el);
      return { height: el.getBoundingClientRect().height, color: cs.color, weight: cs.fontWeight, size: cs.fontSize, border: cs.borderTopWidth };
    });
    expect(jan).toEqual({ height: 48, color: "rgb(138, 138, 148)", weight: "600", size: "15px", border: "0px" });
  });
});

test.describe("month tile focus, hover and press", () => {
  const ID = "choices-month-grid-current-year";
  const read = (page: Page, label: string) =>
    page.getByRole("link", { name: label }).evaluate((el) => {
      const cs = getComputedStyle(el);
      return {
        background: cs.backgroundColor,
        transform: cs.transform,
        outlineStyle: cs.outlineStyle,
        outlineWidth: cs.outlineWidth,
        outlineColor: cs.outlineColor,
        outlineOffset: cs.outlineOffset,
      };
    });

  test("keyboard focus draws the 3px focus ring, offset 3px", async ({ page }) => {
    await open(page, ID);
    await page.keyboard.press("Tab");
    await expect(page.locator(":focus")).toHaveText("Jan");
    expect(await read(page, "Jan")).toMatchObject({
      outlineStyle: "solid",
      outlineWidth: "3px",
      outlineColor: "rgb(194, 80, 10)",
      outlineOffset: "3px",
    });
    // The selected month takes the ring too.
    await page.getByRole("link", { name: "Dec" }).focus();
    expect(await read(page, "Dec")).toMatchObject({ outlineStyle: "solid", outlineWidth: "3px" });
  });

  test("on a hover device the default tile fills on hover; the selected tile keeps its accent", async ({ page }) => {
    await open(page, ID);
    expect(await page.evaluate(() => matchMedia("(hover: hover)").matches)).toBe(true);
    expect((await read(page, "Jan")).background).toBe("rgb(255, 255, 255)");
    await page.getByRole("link", { name: "Jan" }).hover();
    expect((await read(page, "Jan")).background).toBe("rgb(244, 244, 246)");
    await page.getByRole("link", { name: "Dec" }).hover();
    expect((await read(page, "Dec")).background).toBe("rgb(255, 103, 9)");
  });

  test("a press shifts the tile 1px down", async ({ page }) => {
    await open(page, ID);
    const jan = page.getByRole("link", { name: "Jan" });
    expect((await read(page, "Jan")).transform).toBe("none");
    await jan.hover();
    await page.mouse.down();
    expect((await read(page, "Jan")).transform).toBe("matrix(1, 0, 0, 1, 0, 1)");
    await page.mouse.up();
  });

  test("an unavailable month shows no hover, press or focus look", async ({ page }) => {
    await open(page, "choices-month-grid-joined-year");
    const jan = page.getByText("Jan", { exact: true });
    const look = () =>
      jan.evaluate((el) => {
        const cs = getComputedStyle(el);
        return { background: cs.backgroundColor, transform: cs.transform, outline: cs.outlineStyle };
      });
    const idle = await look();
    await jan.hover({ force: true });
    await page.mouse.down();
    expect(await look()).toEqual(idle);
    await page.mouse.up();
    expect(idle).toEqual({ background: "rgba(0, 0, 0, 0)", transform: "none", outline: "none" });
  });

  test.describe("on a touch device", () => {
    test.use({ hasTouch: true, isMobile: true });

    test("a tap leaves no hover look behind", async ({ page }) => {
      await open(page, ID);
      expect(await page.evaluate(() => matchMedia("(hover: hover)").matches)).toBe(false);
      await page.getByRole("link", { name: "Jan" }).hover();
      expect((await read(page, "Jan")).background).toBe("rgb(255, 255, 255)");
    });
  });
});

test.describe("derived icon", () => {
  test("pause-filled is two solid white bars, 18 px, drawn like play-filled", async ({ page }) => {
    await open(page, "icon-pause-filled-18");
    const svg = page.locator("[data-story] svg");
    expect(await svg.evaluate((el) => el.getBoundingClientRect().width)).toBe(18);
    expect(await svg.getAttribute("aria-hidden")).toBe("true");
    const path = svg.locator("path");
    expect(await path.getAttribute("d")).toBe("M7 5h3.5v14H7zM13.5 5H17v14h-3.5z");
    expect(await path.evaluate((el) => getComputedStyle(el).fill)).toBe("rgb(255, 255, 255)");
    expect(await svg.evaluate((el) => getComputedStyle(el).stroke)).toBe("none");
  });
});

test.describe("filter chips with a count", () => {
  test.use({ viewport: viewports.admin });

  test("the count is announced once, with the label", async ({ page }) => {
    await open(page, "choices-filter-chip-count-row");
    const group = page.getByRole("group", { name: "Filter" });
    for (const name of ["Needs you 2", "Agents answering 14", "With entrepreneurs 5", "Quiet 31"]) {
      await expect(group.getByRole("button", { name, exact: true })).toHaveCount(1);
    }
    // No second stop and no separate text node for the count outside the button.
    await expect(group.getByRole("button")).toHaveCount(4);
    expect(await group.getByRole("button", { name: "Quiet 31" }).evaluate((el) => el.querySelectorAll("[aria-label]").length)).toBe(0);
  });
});

test.describe("photo action tiles", () => {
  test("are buttons with the label as their name, and the icon is hidden", async ({ page }) => {
    await open(page, "buttons-tile-photo-row");
    for (const name of ["Take a photo", "Choose photos"]) {
      const tile = page.getByRole("button", { name, exact: true });
      await expect(tile).toHaveCount(1);
      expect(await tile.evaluate((el) => el.querySelector("svg")?.getAttribute("aria-hidden"))).toBe("true");
      expect(await tile.evaluate((el) => el.getBoundingClientRect().height)).toBe(120);
    }
  });

  test("Enter, Space and a press each call the handler once", async ({ page }) => {
    await open(page, "buttons-tile-photo-row");
    const camera = page.getByRole("button", { name: "Take a photo" });
    await camera.focus();
    await page.keyboard.press("Enter");
    expect((await clicks(page))["buttons-tile-camera"]).toBe(1);
    await page.keyboard.press("Space");
    expect((await clicks(page))["buttons-tile-camera"]).toBe(2);
    await page.getByRole("button", { name: "Choose photos" }).click();
    expect((await clicks(page))["buttons-tile-library"]).toBe(1);
  });

  test("Tab reaches the two tiles in reading order", async ({ page }) => {
    await open(page, "buttons-tile-photo-row");
    await page.keyboard.press("Tab");
    await expect(page.locator(":focus")).toHaveText("Take a photo");
    await page.keyboard.press("Tab");
    await expect(page.locator(":focus")).toHaveText("Choose photos");
  });
});

test.describe("logo choices", () => {
  test("a logo option is one toggle button that says which one is picked", async ({ page }) => {
    await open(page, "choices-choice-card-compact-brand-selected");
    const picked = page.getByRole("button", { name: /Option A, your pick/ });
    await expect(picked).toHaveCount(1);
    await expect(picked).toHaveAttribute("aria-pressed", "true");
    await expect(picked).toContainText("KASI COALS");
    await open(page, "choices-choice-card-compact-brand-unselected");
    await expect(page.getByRole("button", { name: /Option C/ })).toHaveAttribute("aria-pressed", "false");
  });

  test("the logo preview takes the client's colours as data", async ({ page }) => {
    await open(page, "status-logo-preview-card");
    const colours = await page.locator("[data-story] > *").evaluate((el) => {
      const cs = getComputedStyle(el);
      return { background: cs.backgroundColor, color: cs.color, height: el.getBoundingClientRect().height };
    });
    expect(colours).toEqual({ background: "rgb(28, 25, 23)", color: "rgb(245, 184, 74)", height: 140 });
  });
});

test.describe("colour swatches", () => {
  test("are a named group of four, each box in its own colour with its name under it", async ({ page }) => {
    await open(page, "status-swatch-row");
    const group = page.getByRole("group", { name: "My colours" });
    await expect(group.locator(".ss-swatch")).toHaveCount(4);
    const first = group.locator(".ss-swatch").first();
    await expect(first).toContainText("Charcoal");
    expect(await first.locator(".ss-swatch__box").evaluate((el) => getComputedStyle(el).backgroundColor)).toBe("rgb(28, 25, 23)");
    expect(await group.locator("[tabindex], a, button").count()).toBe(0);
  });
});

test.describe("step flow", () => {
  test.use({ viewport: viewports.admin });

  test("is an ordered list; the lines are decorative and the last step has none", async ({ page }) => {
    await open(page, "status-step-flow-rules");
    const list = page.getByRole("list", { name: "When an owner goes quiet" });
    await expect(list.getByRole("listitem")).toHaveCount(4);
    const connectors = page.locator(".ss-step-connector");
    await expect(connectors).toHaveCount(3);
    for (let i = 0; i < 3; i++) await expect(connectors.nth(i)).toHaveAttribute("aria-hidden", "true");
    await expect(list.getByRole("listitem").last().locator(".ss-step-connector")).toHaveCount(0);
    expect(await connectors.first().evaluate((el) => ({ h: el.getBoundingClientRect().height, bg: getComputedStyle(el).backgroundColor }))).toEqual({
      h: 2,
      bg: "rgb(226, 226, 231)",
    });
  });
});

test.describe("voice note player", () => {
  test.use({ viewport: viewports.admin });
  const ID = "status-live-audio-player";

  test("play and pause follow the audio element, and the name says what a press does", async ({ page }) => {
    const blocked = await open(page, ID);
    const button = page.getByRole("button", { name: "Play" });
    await expect(button).toHaveCount(1);
    await button.click();
    const pause = page.getByRole("button", { name: "Pause" });
    await expect(pause).toHaveCount(1);
    expect(await page.locator("audio").evaluate((a: HTMLAudioElement) => a.paused)).toBe(false);
    // The playhead moves while it plays.
    await expect
      .poll(async () => Number(await page.getByRole("slider").getAttribute("aria-valuenow")), { timeout: 5000 })
      .toBeGreaterThanOrEqual(1);
    await pause.click();
    await expect(page.getByRole("button", { name: "Play" })).toHaveCount(1);
    expect(await page.locator("audio").evaluate((a: HTMLAudioElement) => a.paused)).toBe(true);
    expect(blocked).toEqual([]);
  });

  test("Space on the focused play button plays", async ({ page }) => {
    await open(page, ID);
    await page.getByRole("button", { name: "Play" }).focus();
    await page.keyboard.press("Space");
    await expect(page.getByRole("button", { name: "Pause" })).toHaveCount(1);
  });

  test("the waveform is a slider: arrow keys, Home and End scrub, and it speaks the time", async ({ page }) => {
    await open(page, ID);
    const slider = page.getByRole("slider", { name: "Position in the voice note" });
    await expect(slider).toHaveCount(1);
    await expect(slider).toHaveAttribute("aria-valuemin", "0");
    await expect(slider).toHaveAttribute("aria-valuemax", "31");
    await expect(slider).toHaveAttribute("aria-valuenow", "0");
    await expect(slider).toHaveAttribute("aria-valuetext", "0:00 of 0:31");
    await slider.focus();
    await page.keyboard.press("ArrowRight");
    await expect(slider).toHaveAttribute("aria-valuenow", "5");
    await expect(slider).toHaveAttribute("aria-valuetext", "0:05 of 0:31");
    expect(await page.locator("audio").evaluate((a: HTMLAudioElement) => a.currentTime)).toBeCloseTo(5, 0);
    await page.keyboard.press("ArrowUp");
    await expect(slider).toHaveAttribute("aria-valuenow", "10");
    await page.keyboard.press("ArrowLeft");
    await page.keyboard.press("ArrowDown");
    await expect(slider).toHaveAttribute("aria-valuenow", "0");
    await page.keyboard.press("ArrowLeft");
    await expect(slider).toHaveAttribute("aria-valuenow", "0");
    await page.keyboard.press("End");
    await expect(slider).toHaveAttribute("aria-valuenow", "31");
    await page.keyboard.press("ArrowRight");
    await expect(slider).toHaveAttribute("aria-valuenow", "31");
    await page.keyboard.press("Home");
    await expect(slider).toHaveAttribute("aria-valuenow", "0");
  });

  test("a press on a bar lands on that bar: first, middle and last", async ({ page }) => {
    await open(page, ID);
    const slider = page.getByRole("slider");
    const bars = page.locator(".ss-audio-player__bar");
    const dark = page.locator('.ss-audio-player__bar[data-played="true"]');
    const pressBar = async (index: number) => {
      const box = await bars.nth(index).boundingBox();
      if (!box) throw new Error(`no box for bar ${index}`);
      await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
    };
    // The 40 bars are 237 px wide inside a much wider box: the mapping follows the bars, not the box.
    const wave = await slider.boundingBox();
    const last = await bars.nth(39).boundingBox();
    if (!wave || !last) throw new Error("no boxes");
    expect(wave.width).toBeGreaterThan(last.x + last.width - wave.x + 100);

    await pressBar(0);
    await expect(slider).toHaveAttribute("aria-valuenow", "0");
    await expect(dark).toHaveCount(0);
    await pressBar(20);
    // Bar 20 centre is (20 x 6 + 1.5) / 237 = 51.3% of 31 s: 16 s, and the bars up to and including it are dark.
    await expect(slider).toHaveAttribute("aria-valuenow", "16");
    await expect(dark).toHaveCount(21);
    await pressBar(39);
    await expect(slider).toHaveAttribute("aria-valuenow", "31");
    await expect(dark).toHaveCount(40);
    expect(await page.locator("audio").evaluate((a: HTMLAudioElement) => a.currentTime)).toBeGreaterThan(30);
    // A press in the empty space right of the bars is the end, and one left of the first bar is the start.
    await page.mouse.click(wave.x + wave.width - 4, wave.y + wave.height / 2);
    await expect(slider).toHaveAttribute("aria-valuenow", "31");
  });

  test("a drag scrubs along the bars", async ({ page }) => {
    await open(page, ID);
    const slider = page.getByRole("slider");
    const bars = page.locator(".ss-audio-player__bar");
    const from = await bars.nth(4).boundingBox();
    const to = await bars.nth(30).boundingBox();
    if (!from || !to) throw new Error("no boxes");
    await page.mouse.move(from.x + 1.5, from.y + 10);
    await page.mouse.down();
    await page.mouse.move(to.x + 1.5, to.y + 10, { steps: 5 });
    await page.mouse.up();
    // Bar 30 centre: (30 x 6 + 1.5) / 237 = 76.6% of 31 s.
    await expect(slider).toHaveAttribute("aria-valuenow", "24");
    await expect(page.locator('.ss-audio-player__bar[data-played="true"]')).toHaveCount(31);
  });

  test("modified arrow keys are left to the browser", async ({ page }) => {
    await open(page, ID);
    const slider = page.getByRole("slider");
    await slider.focus();
    await page.keyboard.press("ArrowRight");
    await expect(slider).toHaveAttribute("aria-valuenow", "5");
    type KeyInit = { key: string; altKey?: boolean; metaKey?: boolean; ctrlKey?: boolean; shiftKey?: boolean };
    const prevented = (init: KeyInit) =>
      slider.evaluate((el: HTMLElement, eventInit: KeyInit) => {
        const event = new KeyboardEvent("keydown", { ...eventInit, bubbles: true, cancelable: true });
        el.dispatchEvent(event);
        return event.defaultPrevented;
      }, init);
    expect(await prevented({ key: "ArrowLeft", altKey: true })).toBe(false);
    expect(await prevented({ key: "ArrowLeft", metaKey: true })).toBe(false);
    expect(await prevented({ key: "ArrowLeft", ctrlKey: true })).toBe(false);
    expect(await prevented({ key: "ArrowRight", shiftKey: true })).toBe(false);
    expect(await prevented({ key: "Home", metaKey: true })).toBe(false);
    await expect(slider).toHaveAttribute("aria-valuenow", "5");
    // The bare key still scrubs, and is handled.
    expect(await prevented({ key: "ArrowLeft" })).toBe(true);
    await expect(slider).toHaveAttribute("aria-valuenow", "0");
  });

  test("the bars are hidden from assistive technology, and the slider is the one stop", async ({ page }) => {
    await open(page, ID);
    const bars = page.locator(".ss-audio-player__bar");
    expect(await bars.count()).toBe(40);
    expect(await bars.evaluateAll((all) => all.every((el) => el.getAttribute("aria-hidden") === "true"))).toBe(true);
    await page.keyboard.press("Tab");
    await expect(page.getByRole("button", { name: "Play" })).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(page.getByRole("slider")).toBeFocused();
    // The focus ring is drawn on the slider.
    expect(await page.getByRole("slider").evaluate((el) => getComputedStyle(el).outlineStyle)).toBe("solid");
  });

  test("the board look: 14 of 40 bars played, the length reads 0:31", async ({ page }) => {
    await open(page, "status-audio-player-voice-note");
    await expect(page.locator('.ss-audio-player__bar[data-played="true"]')).toHaveCount(14);
    await expect(page.getByText("0:31", { exact: true })).toHaveCount(1);
    await expect(page.getByRole("slider")).toHaveAttribute("aria-valuetext", "0:10 of 0:31");
  });
});
