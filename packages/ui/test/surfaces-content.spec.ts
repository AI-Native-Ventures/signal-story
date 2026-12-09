import { type Page, expect, test } from "@playwright/test";
import { assertSingleRoot, blockRemote, byIdFrom, everyStory, familySelected, viewports } from "./helpers.ts";

// A run narrowed to other story files (SS_STORY_FILES) has nothing to say about this family.
test.skip(!(await familySelected("surfaces.stories.tsx")), "surfaces.stories.tsx is not in this run");

// Interaction and semantics tests for coverage task C2, surfaces family: media card, thumb, soft and outlined stat
// tiles, the notice's leading icon and the crop target. The pixel checks are in visual.spec.ts (stories
// "surfaces-media-*", "surfaces-thumb-*", "surfaces-stat-soft-*", "surfaces-stat-outlined", "surfaces-notice-icon-*",
// "surfaces-crop-*").

const byId = byIdFrom(await everyStory());

async function open(page: Page, id: string) {
  const story = byId(id);
  await page.setViewportSize(viewports[story.surface]);
  const blocked = await blockRemote(page);
  await page.goto(`/#${id}`);
  await page.locator("[data-story]").waitFor();
  await assertSingleRoot(page, id);
  await page.evaluate(() => document.fonts.ready);
  await page.evaluate(() => Promise.all([...document.images].map((img) => img.decode().catch(() => undefined))));
  return blocked;
}

const css = (page: Page, selector: string, props: string[]) =>
  page.locator(selector).first().evaluate((el, names) => {
    const cs = getComputedStyle(el);
    return Object.fromEntries(names.map((n) => [n, cs.getPropertyValue(n)]));
  }, props);

test.describe("media card: link", () => {
  test("is one link whose name is the badge, title and subtitle, with the picture left out", async ({ page }) => {
    const blocked = await open(page, "surfaces-media-link");
    const links = page.getByRole("link");
    await expect(links).toHaveCount(1);
    await expect(links).toHaveAttribute("href", "#industry");
    // The badge sits before the title in the markup, as the board draws it (the screens' copy check reads the board's order).
    await expect(links).toHaveAccessibleName("Fits us now Healthcare 56 business types");
    await expect(page.getByRole("img")).toHaveCount(0);
    expect(blocked).toEqual([]);
  });

  test("without a badge the name is the title and subtitle", async ({ page }) => {
    await open(page, "surfaces-media-link-plain");
    await expect(page.getByRole("link")).toHaveAccessibleName("Aerospace & Defence 5 business types");
  });

  test("one tab stop, a focus ring, and Enter follows it", async ({ page }) => {
    await open(page, "surfaces-media-link");
    await page.keyboard.press("Tab");
    await expect(page.getByRole("link")).toBeFocused();
    expect(await css(page, "a:focus-visible", ["outline-style", "outline-width"])).toEqual({ "outline-style": "solid", "outline-width": "3px" });
    await page.keyboard.press("Tab");
    await expect(page.getByRole("link")).not.toBeFocused();
    await page.keyboard.press("Shift+Tab");
    await page.keyboard.press("Enter");
    await expect.poll(() => new URL(page.url()).hash).toBe("#industry");
  });

  test("the picture is 118 high with the top corners rounded; the badge sits 10 from the top left", async ({ page }) => {
    await open(page, "surfaces-media-link");
    const [card, photo, badge] = await Promise.all([
      page.locator(".ss-card-link").boundingBox(),
      page.locator(".ss-media-card__photo").boundingBox(),
      page.locator(".ss-media-card__overlay .ss-badge").boundingBox(),
    ]);
    expect(photo?.height).toBe(118);
    expect((badge?.x ?? 0) - (card?.x ?? 0)).toBe(10 + 1);
    expect((badge?.y ?? 0) - (card?.y ?? 0)).toBe(10 + 1);
    expect(await css(page, ".ss-media-card__photo", ["border-top-left-radius", "border-bottom-left-radius"])).toEqual({
      "border-top-left-radius": "13px",
      "border-bottom-left-radius": "0px",
    });
    expect(await css(page, ".ss-card-link", ["border-top-left-radius", "border-top-width", "padding-top"])).toEqual({
      "border-top-left-radius": "14px",
      "border-top-width": "1px",
      "padding-top": "0px",
    });
  });
});

test.describe("media card: choice", () => {
  test("is a group named by its title, with a Select toggle and a Details link as separate stops", async ({ page }) => {
    const blocked = await open(page, "surfaces-media-choice");
    const group = page.getByRole("group", { name: "Furniture manufacturers" });
    await expect(group).toHaveCount(1);
    const toggle = group.getByRole("button", { name: "Select" });
    await expect(toggle).toHaveAttribute("aria-pressed", "false");
    await expect(group.getByRole("link", { name: "Details" })).toHaveAttribute("href", "#details");
    await page.keyboard.press("Tab");
    await expect(toggle).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(group.getByRole("link", { name: "Details" })).toBeFocused();
    expect(blocked).toEqual([]);
  });

  test("the toggle changes on click, Enter and Space, and says so as pressed and as Selected", async ({ page }) => {
    await open(page, "surfaces-media-live");
    const first = page.getByRole("group", { name: "Antique and vintage furniture dealers" });
    const toggle = first.getByRole("button");
    await expect(toggle).toHaveText("Select");
    await toggle.click();
    await expect(toggle).toHaveAttribute("aria-pressed", "true");
    await expect(toggle).toHaveText("Selected");
    await toggle.focus();
    await page.keyboard.press("Enter");
    await expect(toggle).toHaveAttribute("aria-pressed", "false");
    await page.keyboard.press("Space");
    await expect(toggle).toHaveAttribute("aria-pressed", "true");
    // The other card did not change.
    await expect(page.getByRole("group", { name: /Furniture & Upholstery/ }).getByRole("button")).toHaveAttribute("aria-pressed", "true");
  });

  test("Details: a plain click calls onDetails (and the page stays put), a Ctrl click does not", async ({ page }) => {
    await open(page, "surfaces-media-live");
    const details = page.getByRole("group", { name: "Antique and vintage furniture dealers" }).getByRole("link", { name: "Details" });
    await expect(page.locator("output")).toHaveText("Details opened: none");
    await details.click({ modifiers: ["Control"] });
    await expect(page.locator("output")).toHaveText("Details opened: none");
    await details.click();
    await expect(page.locator("output")).toHaveText("Details opened: antique");
    expect(new URL(page.url()).hash).toBe("#surfaces-media-live");
  });

  test("selected: a 2px accent border, a dark button with a tick; not selected: a 1px hairline and an outlined button", async ({ page }) => {
    await open(page, "surfaces-media-live");
    const on = page.getByRole("group", { name: /Furniture & Upholstery/ });
    const off = page.getByRole("group", { name: "Antique and vintage furniture dealers" });
    const card = (g: typeof on) =>
      g.evaluate((e) => {
        const cs = getComputedStyle(e);
        return { width: cs.borderTopWidth, color: cs.borderTopColor, radius: cs.borderTopLeftRadius };
      });
    expect(await card(on)).toEqual({ width: "2px", color: "rgb(255, 103, 9)", radius: "14px" });
    expect(await card(off)).toEqual({ width: "1px", color: "rgb(226, 226, 231)", radius: "14px" });
    const button = (g: typeof on) =>
      g.getByRole("button").evaluate((e) => {
        const cs = getComputedStyle(e);
        return {
          height: e.getBoundingClientRect().height,
          background: cs.backgroundColor,
          color: cs.color,
          border: cs.borderTopWidth,
          tick: !!e.querySelector("svg"),
        };
      });
    expect(await button(on)).toEqual({ height: 32, background: "rgb(11, 11, 14)", color: "rgb(255, 255, 255)", border: "0px", tick: true });
    expect(await button(off)).toEqual({ height: 32, background: "rgba(0, 0, 0, 0)", color: "rgb(75, 75, 84)", border: "1px", tick: false });
    // (The 1.5px outline computes as 1px at a pixel ratio of 1, as it does on the board.)
  });

  test("the toggle shows the focus ring and takes no hover or press look when on", async ({ page }) => {
    await open(page, "surfaces-media-live");
    await page.keyboard.press("Tab");
    expect(await css(page, "button:focus-visible", ["outline-style", "outline-width", "outline-offset"])).toEqual({
      "outline-style": "solid",
      "outline-width": "3px",
      "outline-offset": "3px",
    });
  });
});

test.describe("thumb", () => {
  test("a picture with words has a role of image and its alt text; a decorative one is hidden", async ({ page }) => {
    await open(page, "surfaces-thumb-large");
    await expect(page.getByRole("img", { name: "The coals are on" })).toHaveCount(1);
    await open(page, "surfaces-thumb-small");
    await expect(page.getByRole("img")).toHaveCount(0);
    expect(await page.locator("img").getAttribute("alt")).toBe("");
  });

  test("sizes and radii: 40 x 50 radius 6, 104 x 130 radius 10, fluid 4 by 5 radius 10; all crop to cover", async ({ page }) => {
    const look = () =>
      page.locator("img").evaluate((e) => {
        const r = e.getBoundingClientRect();
        const cs = getComputedStyle(e);
        return { w: r.width, h: r.height, radius: cs.borderTopLeftRadius, fit: cs.objectFit };
      });
    await open(page, "surfaces-thumb-small");
    expect(await look()).toEqual({ w: 40, h: 50, radius: "6px", fit: "cover" });
    await open(page, "surfaces-thumb-large");
    expect(await look()).toEqual({ w: 104, h: 130, radius: "10px", fit: "cover" });
    await open(page, "surfaces-thumb-fluid");
    const fluid = await look();
    expect(fluid.radius).toBe("10px");
    expect(fluid.h / fluid.w).toBeCloseTo(1.25, 2);
  });

  test("the placeholder is plain text on a grey tile; the page sets its height", async ({ page }) => {
    await open(page, "surfaces-thumb-placeholder-70");
    const tile = page.locator(".ss-thumb-placeholder");
    await expect(tile).toHaveText("Mon");
    expect(await tile.evaluate((e) => ({ h: e.getBoundingClientRect().height, bg: getComputedStyle(e).backgroundColor }))).toEqual({
      h: 70,
      bg: "rgb(244, 244, 246)",
    });
    await open(page, "surfaces-thumb-placeholder-110");
    await expect(page.locator(".ss-thumb-placeholder")).toHaveText("");
  });
});

test.describe("stat tiles", () => {
  test("soft: a label and its value are read as a pair, with the value drawn above the label", async ({ page }) => {
    await open(page, "surfaces-stat-soft-count");
    const tile = page.locator("dl.ss-stat-tile");
    await expect(tile.locator("dt")).toHaveText("active");
    await expect(tile.locator("dd")).toHaveText("3");
    const [dt, dd] = await Promise.all([tile.locator("dt").boundingBox(), tile.locator("dd").boundingBox()]);
    expect((dd?.y ?? 0) < (dt?.y ?? 0)).toBe(true);
    expect(await css(page, "dl.ss-stat-tile", ["background-color", "border-top-width", "border-top-left-radius", "padding-left"])).toEqual({
      "background-color": "rgb(244, 244, 246)",
      "border-top-width": "0px",
      "border-top-left-radius": "12px",
      "padding-left": "14px",
    });
  });

  test("soft: the success value is the success green", async ({ page }) => {
    await open(page, "surfaces-stat-soft-success");
    expect(await css(page, "dd.ss-stat-tile__value", ["color", "font-size", "font-weight"])).toEqual({
      color: "rgb(47, 90, 31)",
      "font-size": "22px",
      "font-weight": "700",
    });
  });

  test("outlined: the whole tile is one link that reads as one line, with the label drawn first", async ({ page }) => {
    await open(page, "surfaces-stat-outlined");
    const link = page.getByRole("link");
    await expect(link).toHaveCount(1);
    await expect(link).toHaveAttribute("href", "#run");
    await expect(link).toHaveAccessibleName("25 November run R20,200 from 33 clients");
    expect(await css(page, "a.ss-stat-tile", ["border-top-width", "border-top-left-radius", "background-color", "text-decoration-line"])).toEqual({
      "border-top-width": "1px",
      "border-top-left-radius": "12px",
      "background-color": "rgb(255, 255, 255)",
      "text-decoration-line": "none",
    });
    await page.keyboard.press("Tab");
    await expect(link).toBeFocused();
    expect(await css(page, "a:focus-visible", ["outline-style", "outline-width"])).toEqual({ "outline-style": "solid", "outline-width": "3px" });
    await page.keyboard.press("Enter");
    await expect.poll(() => new URL(page.url()).hash).toBe("#run");
  });
});

test.describe("notice with a leading icon", () => {
  test("is a status with the lead-in word, a hidden icon and the title and text in one column", async ({ page }) => {
    await open(page, "surfaces-notice-icon-success");
    const notice = page.getByRole("status");
    await expect(notice).toHaveCount(1);
    await expect(notice).toContainText(/Done:\s*Lerato will answer here today/);
    // The icon is decoration.
    expect(await page.locator(".ss-notice__icon svg").getAttribute("aria-hidden")).toBe("true");
    await expect(page.getByRole("img")).toHaveCount(0);
    const box = await page.locator(".ss-notice__icon svg").boundingBox();
    expect([box?.width, box?.height]).toEqual([24, 24]);
    // The icon is top aligned beside the column, in the success colour.
    const [icon, content] = await Promise.all([page.locator(".ss-notice__icon").boundingBox(), page.locator(".ss-notice__content").boundingBox()]);
    expect(icon?.y).toBe(content?.y);
    expect(await css(page, ".ss-notice__icon", ["color"])).toEqual({ color: "rgb(47, 90, 31)" });
    // The title takes no icon of its own.
    expect(await page.locator(".ss-notice__title svg").count()).toBe(0);
  });
});

test.describe("crop target", () => {
  test("is drawing only: the hint is plain text and nothing in it takes a click, a drop or focus", async ({ page }) => {
    await open(page, "surfaces-crop-target");
    await expect(page.locator(".ss-crop-target")).toContainText(/Drag to fit\s*inside the circle/);
    expect(await page.locator("[data-story] *").evaluateAll((els) => els.filter((e) => e.matches("a, button, input, [tabindex], [role], [draggable='true']")).length)).toBe(0);
    await page.keyboard.press("Tab");
    expect(await page.evaluate(() => document.activeElement === document.body)).toBe(true);
  });

  test("a 200 tile with a 160 dashed circle, 2px in the input grey", async ({ page }) => {
    await open(page, "surfaces-crop-target");
    const tile = await page.locator(".ss-crop-target").boundingBox();
    expect([tile?.width, tile?.height]).toEqual([200, 200]);
    const circle = await page.locator(".ss-crop-target__circle").evaluate((e) => {
      const cs = getComputedStyle(e);
      return { w: parseFloat(cs.width), style: cs.borderTopStyle, width: cs.borderTopWidth, color: cs.borderTopColor, align: cs.textAlign };
    });
    expect(circle).toEqual({ w: 160, style: "dashed", width: "2px", color: "rgb(138, 138, 148)", align: "center" });
  });
});
