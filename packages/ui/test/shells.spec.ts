import { type Page, expect, test } from "@playwright/test";
import { PNG } from "pngjs";
import { allStories, blockRemote, familySelected, viewports } from "./helpers.ts";

// A run narrowed to other story files (SS_STORY_FILES) has nothing to say about this family.
test.skip(!(await familySelected("shells.stories.tsx")), "shells.stories.tsx is not in this run");

// Shells: landmarks, keyboard order, the current item, disabled items, hover on touch, and the frame geometry.
// The pixel checks are in visual.spec.ts (stories "shells-*"); the focus ring check is in interaction.spec.ts.

async function open(page: Page, id: string) {
  const blocked = await blockRemote(page);
  await page.goto(`/#${id}`);
  await page.locator("[data-story]").waitFor();
  await page.evaluate(() => document.fonts.ready);
  return blocked;
}

const followed = (page: Page) => page.evaluate(() => (window as unknown as { __ssNav?: string[] }).__ssNav ?? []);
const calls = (page: Page) => page.evaluate(() => (window as unknown as { __ssCalls?: string[] }).__ssCalls ?? []);

/** Presses Tab once per expected name and checks that focus lands on each in order, then leaves the list. */
async function expectTabOrder(page: Page, scope: string, names: string[]) {
  for (const name of names) {
    await page.keyboard.press("Tab");
    const focused = await page.evaluate(() => {
      const el = document.activeElement as HTMLElement | null;
      return el ? (el.textContent ?? "").trim() : "";
    });
    expect(focused).toBe(name);
  }
  await page.keyboard.press("Tab");
  const inside = await page.evaluate((selector) => Boolean(document.activeElement?.closest(selector)), scope);
  expect(inside, "the next Tab leaves the list").toBe(false);
}

const ADMIN_ITEMS = [
  "Home",
  "Channels",
  "Pipeline",
  "Needs a person5",
  "Lead discovery",
  "Outreach",
  "Previews",
  "Clients",
  "Requests",
  "Setup",
  "Posts",
  "Revenue",
  "Entrepreneurs",
  "Agents",
  "Settings",
];

test.describe("admin nav", () => {
  test.use({ viewport: viewports.admin, deviceScaleFactor: 1 });

  test("is a landmark named Admin, with 15 links in 4 groups and the current page marked", async ({ page }) => {
    const blocked = await open(page, "shells-live-admin-nav");
    await expect(page.getByRole("navigation", { name: "Admin" })).toHaveCount(1);
    const nav = page.getByRole("navigation", { name: "Admin" });
    await expect(nav.getByRole("link")).toHaveCount(15);
    // One current item, and it is Settings.
    const current = nav.locator('[aria-current="page"]');
    await expect(current).toHaveCount(1);
    await expect(current).toHaveText("Settings");
    // Four lists: the first has no name, the others are named by their headings (written in capitals by CSS only).
    await expect(nav.getByRole("list")).toHaveCount(4);
    for (const [name, count] of [
      ["Getting clients", 3],
      ["Keeping clients", 5],
      ["Running it", 3],
    ] as const) {
      await expect(nav.getByRole("list", { name })).toHaveCount(1);
      await expect(nav.getByRole("list", { name }).getByRole("link")).toHaveCount(count);
    }
    expect(await nav.getByText("Getting clients").evaluate((el) => getComputedStyle(el).textTransform)).toBe("uppercase");
    // Icons are decoration: no image role inside the nav, so a link has one name.
    await expect(nav.getByRole("img")).toHaveCount(0);
    expect(blocked).toEqual([]);
  });

  test("the count is part of the link's name ('Needs a person, 5') and drawn as a 22 high red pill", async ({ page }) => {
    await open(page, "shells-live-admin-nav");
    const nav = page.getByRole("navigation", { name: "Admin" });
    const link = nav.getByRole("link", { name: "Needs a person, 5", exact: true });
    await expect(link).toHaveCount(1);
    // The visible text still holds the label, so the name contains it.
    await expect(link).toContainText("Needs a person");
    const pill = link.locator(".ss-count");
    await expect(pill).toHaveText("5");
    expect(
      await pill.evaluate((el) => {
        const s = getComputedStyle(el);
        const r = el.getBoundingClientRect();
        const link = el.closest("a") as HTMLElement;
        return {
          height: r.height,
          minWidth: s.minWidth,
          padding: `${s.paddingTop} ${s.paddingRight} ${s.paddingBottom} ${s.paddingLeft}`,
          radius: s.borderTopLeftRadius,
          fill: s.backgroundColor,
          color: s.color,
          size: s.fontSize,
          weight: s.fontWeight,
          rightGap: Math.round(link.getBoundingClientRect().right - r.right - Number.parseFloat(getComputedStyle(link).paddingRight)),
        };
      }),
    ).toEqual({
      height: 22,
      minWidth: "22px",
      padding: "0px 6px 0px 6px",
      radius: "11px",
      fill: "rgb(142, 27, 27)",
      color: "rgb(255, 255, 255)",
      size: "12px",
      weight: "700",
      rightGap: 0,
    });
    // Every other link keeps its plain name.
    await expect(nav.locator(".ss-count")).toHaveCount(1);
    await expect(nav.getByRole("link", { name: "Agents", exact: true })).toHaveCount(1);
  });

  test("a count of 0 draws nothing and leaves the plain name", async ({ page }) => {
    await open(page, "shells-live-admin-nav-disabled");
    const nav = page.getByRole("navigation", { name: "Admin" });
    await expect(nav.locator(".ss-count")).toHaveCount(0);
    await expect(nav.getByRole("link", { name: "Needs a person", exact: true })).toHaveCount(1);
  });

  test("Tab reaches every item in order, and Enter follows the focused one", async ({ page }) => {
    await open(page, "shells-live-admin-nav");
    await expectTabOrder(page, "nav", ADMIN_ITEMS);
    await page.getByRole("link", { name: "Pipeline" }).focus();
    await page.keyboard.press("Enter");
    await page.getByRole("link", { name: "Home" }).click();
    expect(await followed(page)).toEqual(["shells-live-admin-nav:pipeline", "shells-live-admin-nav:home"]);
  });

  test("a disabled item has no href, is a dimmed link in the tab order and does not fire", async ({ page }) => {
    await open(page, "shells-live-admin-nav-disabled");
    const nav = page.getByRole("navigation", { name: "Admin" });
    const pipeline = nav.getByRole("link", { name: "Pipeline", disabled: true });
    await expect(pipeline).toHaveAttribute("aria-disabled", "true");
    await expect(pipeline).not.toHaveAttribute("href", /.*/);
    // Tab first: a click would move the starting point of keyboard navigation. The dimmed item is a stop like the others.
    await expectTabOrder(page, "nav", ADMIN_ITEMS.map((n) => (n === "Needs a person5" ? "Needs a person" : n)));
    await pipeline.focus();
    await page.keyboard.press("Enter");
    await pipeline.click({ force: true });
    expect(await followed(page)).toEqual([]);
  });
});

test.describe("sub-nav and underline tabs", () => {
  test.use({ viewport: viewports.admin, deviceScaleFactor: 1 });

  test("the sub-nav is a landmark of links in order, the current one marked", async ({ page }) => {
    await open(page, "shells-live-sub-nav");
    const nav = page.getByRole("navigation", { name: "Settings" });
    await expect(nav.getByRole("link")).toHaveCount(5);
    await expect(nav.locator('[aria-current="page"]')).toHaveText("Add-ons");
    await expectTabOrder(page, "nav", ["Plans and prices", "Add-ons", "Rules and timers", "Commission and billing", "Entrepreneurs"]);
    await page.getByRole("link", { name: "Rules and timers" }).click();
    expect(await followed(page)).toEqual(["shells-live-sub-nav:rules"]);
  });

  test("the tab row is links in a landmark, not the tabs widget", async ({ page }) => {
    await open(page, "shells-live-underline-tabs");
    const nav = page.getByRole("navigation", { name: "Agent pages" });
    await expect(nav.getByRole("link")).toHaveCount(5);
    await expect(page.getByRole("tab")).toHaveCount(0);
    await expect(page.getByRole("tablist")).toHaveCount(0);
    await expect(nav.locator('[aria-current="page"]')).toHaveText("Work");
    // Every link is in the tab order (no roving tabindex).
    await expect(nav.locator("a[tabindex]")).toHaveCount(0);
    await expectTabOrder(page, "nav", ["Profile", "Instructions and limits", "Work", "History", "Talk"]);
    await page.getByRole("link", { name: "Talk" }).focus();
    await page.keyboard.press("Enter");
    expect(await followed(page)).toEqual(["shells-live-underline-tabs:Talk"]);
  });
});

test.describe("phone tab bar and top bar", () => {
  test.use({ viewport: viewports.phone, deviceScaleFactor: 1 });

  test("the tab bar is a landmark named Main with the open item marked, bold, with the accent bar", async ({ page }) => {
    await open(page, "shells-live-tab-bar");
    const nav = page.getByRole("navigation", { name: "Main" });
    await expect(nav.getByRole("link")).toHaveCount(4);
    const current = nav.locator('[aria-current="page"]');
    await expect(current).toHaveCount(1);
    await expect(current).toHaveText("Posts");
    await expect(current).toHaveCSS("font-weight", "700");
    await expect(current).toHaveCSS("color", "rgb(11, 11, 14)");
    const bar = await current.evaluate((el) => {
      const s = getComputedStyle(el, "::before");
      const box = el.getBoundingClientRect();
      return { width: s.width, height: s.height, fill: s.backgroundColor, top: s.top, left: s.left, itemWidth: box.width };
    });
    expect(bar).toMatchObject({ width: "32px", height: "3px", fill: "rgb(255, 103, 9)", top: "0px" });
    expect(Number.parseFloat(bar.left)).toBeCloseTo(bar.itemWidth / 2 - 16, 1);
    // Idle items have no bar.
    expect(await nav.getByRole("link", { name: "Home" }).evaluate((el) => getComputedStyle(el, "::before").content)).toBe("none");
    await expectTabOrder(page, "nav", ["Home", "Posts", "Photos", "My plan"]);
  });

  test("the four items share the bar width", async ({ page }) => {
    await open(page, "shells-live-tab-bar");
    const widths = await page.getByRole("navigation", { name: "Main" }).getByRole("link").evaluateAll((els) => els.map((el) => el.getBoundingClientRect().width));
    for (const w of widths) expect(w).toBeCloseTo(97.5, 1);
  });

  test("the shell is 390 x 844 with the bars pinned and the body padded 20 20 0", async ({ page }) => {
    await open(page, "shells-live-phone-shell");
    const geometry = await page.evaluate(() => {
      const rect = (selector: string) => {
        const el = document.querySelector(selector) as HTMLElement;
        const r = el.getBoundingClientRect();
        return { top: r.top, bottom: r.bottom, width: r.width, height: r.height };
      };
      const body = document.querySelector(".ss-phone-shell__body") as HTMLElement;
      const s = getComputedStyle(body);
      return {
        shell: rect(".ss-phone-shell"),
        header: rect("header"),
        body: rect(".ss-phone-shell__body"),
        tabBar: rect(".ss-tab-bar"),
        padding: s.padding,
      };
    });
    expect(geometry.shell).toMatchObject({ width: 390, height: 844 });
    // 56 high plus its 1 px hairline; 64 high plus its 1 px hairline, flush with the bottom edge.
    expect(geometry.header).toMatchObject({ top: 0, height: 57 });
    expect(geometry.tabBar).toMatchObject({ bottom: 844, height: 65 });
    expect(geometry.body.top).toBe(57);
    expect(geometry.body.bottom).toBe(geometry.tabBar.top);
    expect(geometry.padding).toBe("20px 20px 0px");
    await expect(page.getByRole("banner")).toHaveCount(1);
    await expect(page.getByRole("main")).toHaveCount(1);
  });

  test("Tab order on a phone screen is back, then the tab bar; Enter on Back follows it", async ({ page }) => {
    await open(page, "shells-live-phone-shell");
    await page.keyboard.press("Tab");
    await expect(page.getByRole("link", { name: "Back" })).toBeFocused();
    await page.keyboard.press("Enter");
    expect(await followed(page)).toEqual(["shells-live-phone-shell:back"]);
    await expectTabOrder(page, "[class*='ss-phone-shell']", ["Home", "Posts", "Photos", "My plan"]);
  });

  /**
   * Which sides of the focused element's ring are painted. It samples the middle of the ring's band on each side
   * (`offset + width / 2` out from the box edge, whatever the offset is), so a ring that sits outside the box is
   * looked for outside it, and a side that falls off the page or under the shell's clip reads as missing.
   */
  async function ringSides(page: Page) {
    const box = await page.evaluate(() => {
      const el = document.activeElement as HTMLElement;
      const r = el.getBoundingClientRect();
      const s = getComputedStyle(el);
      return {
        x: r.x,
        y: r.y,
        right: r.right,
        bottom: r.bottom,
        band: Number.parseFloat(s.outlineOffset) + Number.parseFloat(s.outlineWidth) / 2,
      };
    });
    const png = PNG.sync.read(await page.screenshot());
    const painted = (x: number, y: number) => {
      const px = Math.round(x);
      const py = Math.round(y);
      if (px < 0 || py < 0 || px >= png.width || py >= png.height) return false;
      const i = (py * png.width + px) * 4;
      const [r = 0, g = 0, b = 0] = [png.data[i], png.data[i + 1], png.data[i + 2]];
      return Math.abs(r - 194) < 14 && Math.abs(g - 80) < 14 && Math.abs(b - 10) < 14;
    };
    const cx = (box.x + box.right) / 2;
    const cy = (box.y + box.bottom) / 2;
    return {
      left: painted(box.x - box.band, cy),
      right: painted(box.right + box.band, cy),
      // Off centre, so the accent bar of the open tab is not what is measured.
      top: painted(box.x + 8, box.y - box.band),
      bottom: painted(cx, box.bottom + box.band),
    };
  }

  for (const [name, tabs] of [
    ["the first tab (Home), against the left edge", 2],
    ["the last tab (My plan), against the right edge", 5],
  ] as const) {
    test(`the focus ring is fully visible on ${name}: all four sides, nothing clipped by the shell`, async ({ page }) => {
      await open(page, "shells-live-phone-shell");
      for (let i = 0; i < tabs; i++) await page.keyboard.press("Tab");
      const focused = page.locator(".ss-tab-bar-item:focus-visible");
      await expect(focused).toHaveCount(1);
      // The pixels first: the ring colour is painted just inside every edge (a ring clipped by the shell leaves a side bare).
      expect(await ringSides(page)).toEqual({ left: true, right: true, top: true, bottom: true });
      // And the cause: 3 px wide, offset -3, so the ring never leaves the item's box.
      await expect(focused).toHaveCSS("outline-width", "3px");
      await expect(focused).toHaveCSS("outline-offset", "-3px");
    });
  }

  test("the chat bar: back, a two line title, the call link; no logo; Tab goes back then call", async ({ page }) => {
    await open(page, "shells-phone-top-bar-chat-client");
    await expect(page.locator(".ss-brand")).toHaveCount(0);
    await expect(page.locator(".ss-phone-top-bar__name")).toHaveText("Nomsa");
    await expect(page.locator(".ss-phone-top-bar__subtitle")).toHaveText("Nomsa Beauty. You look after her.");
    await expect(page.getByRole("link", { name: "Back" })).toHaveCount(1);
    await expect(page.getByRole("link", { name: "Call" })).toHaveCount(1);
    expect(
      await page.evaluate(() => {
        const bar = document.querySelector("header") as HTMLElement;
        const s = getComputedStyle(bar);
        const title = bar.querySelector(".ss-phone-top-bar__title") as HTMLElement;
        const name = getComputedStyle(bar.querySelector(".ss-phone-top-bar__name") as HTMLElement);
        return { gap: s.columnGap, height: bar.getBoundingClientRect().height, grow: getComputedStyle(title).flexGrow, name: `${name.fontSize}/${name.lineHeight}/${name.fontWeight}` };
      }),
    ).toEqual({ gap: "4px", height: 57, grow: "1", name: "17px/22px/700" });
    await open(page, "shells-live-phone-top-bars");
    await page.getByRole("link", { name: "Back" }).nth(1).focus();
    await page.keyboard.press("Tab");
    await expect(page.getByRole("link", { name: "Call" })).toBeFocused();
    await page.keyboard.press("Enter");
    expect(await followed(page)).toEqual(["shells-live-phone-top-bars:call"]);
  });

  test("the help, alerts and account cluster: named links, an unread dot only when there is something unread", async ({ page }) => {
    // Two unread: "Alerts, 2 new" with the 9 px accent dot and its white ring.
    await open(page, "shells-phone-top-bar-calls");
    await expect(page.getByRole("link", { name: "Alerts, 2 new", exact: true })).toHaveCount(1);
    expect(
      await page.locator(".ss-top-bar-actions__alerts .ss-dot").evaluate((el) => {
        const s = getComputedStyle(el);
        const box = el.getBoundingClientRect();
        const link = (el.closest(".ss-top-bar-actions__alerts") as HTMLElement).getBoundingClientRect();
        return { size: s.width, fill: s.backgroundColor, ring: s.borderTopWidth, top: box.top - link.top, right: link.right - box.right };
      }),
    ).toEqual({ size: "9px", fill: "rgb(255, 103, 9)", ring: "2px", top: 9, right: 9 });
    // Nothing unread: no dot, and the name has no count.
    await open(page, "shells-live-phone-top-bars");
    await expect(page.getByRole("link", { name: "Alerts", exact: true })).toHaveCount(1);
    await expect(page.locator(".ss-dot")).toHaveCount(0);
    await expect(page.getByRole("link", { name: "Help with this screen" })).toHaveCount(1);
    await page.getByRole("link", { name: "Help with this screen" }).focus();
    await page.keyboard.press("Tab");
    await expect(page.getByRole("link", { name: "Alerts", exact: true })).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(page.getByRole("link", { name: "My account" })).toBeFocused();
    // Each target is 44 x 44.
    for (const name of ["Help with this screen", "Alerts", "My account"]) {
      const box = await page.getByRole("link", { name, exact: true }).boundingBox();
      expect(box?.width).toBe(44);
      expect(box?.height).toBe(44);
    }
  });

  test("the logo has one name: the wordmark, or the mark when there is no wordmark", async ({ page }) => {
    await open(page, "shells-phone-top-bar-account");
    await expect(page.locator(".ss-brand__name")).toHaveText("Signal Story");
    await expect(page.getByRole("img", { name: "Signal Story" })).toHaveCount(0);
    await expect(page.getByRole("link", { name: "Back" })).toHaveCount(1);
    await open(page, "shells-phone-top-bar-brief");
    await expect(page.locator(".ss-brand__name")).toHaveCount(0);
    await expect(page.getByRole("img", { name: "Signal Story" })).toHaveCount(1);
    // The cluster: help, alerts and account are links with names, and the dot and initials add no second name.
    await expect(page.getByRole("link", { name: "Help with this screen" })).toHaveCount(1);
    await expect(page.getByRole("link", { name: "Alerts, 2 new" })).toHaveCount(1);
    await expect(page.getByRole("link", { name: "My account" })).toHaveCount(1);
  });
});

test.describe("admin shell frame", () => {
  test.use({ viewport: viewports.admin, deviceScaleFactor: 1 });

  test("nav is 232 wide, main is padded 28 32 40 on the page colour, and the nav is not inside main", async ({ page }) => {
    await open(page, "shells-admin-shell-nav");
    const frame = await page.evaluate(() => {
      const nav = document.querySelector("nav.ss-admin-nav") as HTMLElement;
      const main = document.querySelector("main.ss-admin-shell__main") as HTMLElement;
      const ms = getComputedStyle(main);
      return {
        navWidth: nav.getBoundingClientRect().width,
        navInMain: main.contains(nav),
        mainLeft: main.getBoundingClientRect().left,
        padding: ms.padding,
        background: ms.backgroundColor,
        gap: ms.rowGap,
      };
    });
    expect(frame.navWidth).toBe(232);
    expect(frame.navInMain).toBe(false);
    expect(frame.padding).toBe("28px 32px 40px");
    expect(frame.background).toBe("rgb(250, 250, 251)");
    expect(frame.gap).toBe("20px");
    await expect(page.getByRole("main")).toHaveCount(1);
  });
});

const disabledStories = (await allStories()).filter((s) => s.disabled && s.id.startsWith("shells-"));

test.describe("disabled", () => {
  test("the four state components each draw a disabled story", () => {
    expect(disabledStories.map((s) => s.id).sort()).toEqual([
      "shells-nav-item-disabled",
      "shells-sub-nav-item-disabled",
      "shells-tab-bar-item-disabled",
      "shells-tab-disabled",
    ]);
  });

  for (const story of disabledStories) {
    test(`click, Enter and Space do nothing: ${story.id}`, async ({ page }) => {
      await page.setViewportSize(viewports[story.surface]);
      const blocked = await open(page, story.id);
      const control = page.locator('[data-story] [aria-disabled="true"]');
      await expect(control).toHaveCount(1);
      await expect(control).not.toHaveAttribute("href", /.*/);
      // Playwright waits for an aria-disabled element to become "enabled": force the click through.
      await control.click({ force: true });
      await control.focus();
      await page.keyboard.press("Enter");
      await page.keyboard.press("Space");
      expect(await calls(page)).toEqual([]);
      expect(blocked).toEqual([]);
    });
  }
});

/** The look of a control as the pointer sees it. */
const lookOf = (page: Page, selector: string) =>
  page.locator(selector).evaluate((el) => {
    const s = getComputedStyle(el);
    return { background: s.backgroundColor, color: s.color, transform: s.transform };
  });

const IDLE = "rgba(0, 0, 0, 0)";
const FILL = "rgb(244, 244, 246)";

test.describe("hover and press", () => {
  test.use({ viewport: viewports.admin, deviceScaleFactor: 1 });

  test("an idle item greys under a hovering pointer and sinks 1px while pressed", async ({ page }) => {
    await open(page, "shells-live-sub-nav");
    const item = page.getByRole("link", { name: "Rules and timers" });
    expect((await lookOf(page, "a:has-text('Rules and timers')")).background).toBe(IDLE);
    await item.hover();
    expect((await lookOf(page, "a:has-text('Rules and timers')")).background).toBe(FILL);
    await page.mouse.down();
    const pressed = await lookOf(page, "a:has-text('Rules and timers')");
    expect(pressed.background).toBe(FILL);
    expect(pressed.transform).toBe("matrix(1, 0, 0, 1, 0, 1)");
    await page.mouse.up();
  });

  test("the current item keeps its look under the pointer and while pressed", async ({ page }) => {
    await open(page, "shells-live-sub-nav");
    const sel = "a[aria-current='page']";
    const before = await lookOf(page, sel);
    expect(before.background).toBe("rgb(11, 11, 14)");
    await page.locator(sel).hover();
    await page.mouse.down();
    expect(await lookOf(page, sel)).toEqual(before);
    await page.mouse.up();
  });

  test("a disabled item shows no hover or press", async ({ page }) => {
    await open(page, "shells-live-admin-nav-disabled");
    const sel = "a[aria-disabled='true']";
    const before = await lookOf(page, sel);
    await page.locator(sel).hover({ force: true });
    await page.mouse.down();
    expect(await lookOf(page, sel)).toEqual(before);
    await page.mouse.up();
    expect(before.color).toBe("rgb(106, 106, 117)");
  });
});

test.describe("hover on a touch device", () => {
  test.use({ viewport: viewports.admin, deviceScaleFactor: 1, hasTouch: true, isMobile: true });

  test("a pointer resting on an item does not leave it grey where the device cannot hover", async ({ page }) => {
    await open(page, "shells-live-sub-nav");
    expect(await page.evaluate(() => matchMedia("(hover: hover)").matches), "emulated device cannot hover").toBe(false);
    const sel = "a:has-text('Rules and timers')";
    await page.mouse.move(5, 5);
    await page.locator(sel).hover();
    expect((await lookOf(page, sel)).background).toBe(IDLE);
  });
});

test.describe("sticky footer layouts", () => {
  test.use({ viewport: viewports.phone, deviceScaleFactor: 1 });

  // Every footer has the same padding and hairline; the boards differ only in direction, gap, spread and alignment.
  const LAYOUTS = [
    ["shells-sticky-footer-one-action", { dir: "column", gap: "4px", justify: "normal", align: "normal" }],
    ["shells-sticky-footer-caption", { dir: "column", gap: "4px", justify: "normal", align: "normal" }],
    ["shells-sticky-footer-text-only", { dir: "column", gap: "4px", justify: "normal", align: "normal" }],
    ["shells-sticky-footer-composer", { dir: "row", gap: "10px", justify: "normal", align: "center" }],
    ["shells-sticky-footer-chat-actions", { dir: "column", gap: "10px", justify: "normal", align: "normal" }],
    ["shells-sticky-footer-call-controls", { dir: "row", gap: "0px", justify: "space-around", align: "normal" }],
  ] as const;
  for (const [id, want] of LAYOUTS) {
    test(`${id}: direction, gap and spread, with the shared padding 12 20 16 and hairline`, async ({ page }) => {
      await open(page, id);
      const got = await page.locator(".ss-sticky-footer").evaluate((el) => {
        const s = getComputedStyle(el);
        return {
          dir: s.flexDirection,
          gap: s.rowGap === "normal" ? "0px" : s.rowGap,
          justify: s.justifyContent,
          align: s.alignItems,
          padding: s.padding,
          border: `${s.borderTopWidth} ${s.borderTopStyle} ${s.borderTopColor}`,
        };
      });
      expect(got).toEqual({
        dir: want.dir,
        gap: want.gap,
        justify: want.justify,
        align: want.align,
        padding: "12px 20px 16px",
        border: "1px solid rgb(226, 226, 231)",
      });
    });
  }
});

test.describe("pill nav", () => {
  test.use({ viewport: viewports.admin, deviceScaleFactor: 1 });

  test("a landmark of five page links; the open page is aria-current, and none is a toggle", async ({ page }) => {
    const blocked = await open(page, "shells-pill-nav-browser");
    const nav = page.getByRole("navigation", { name: "Browser pages" });
    await expect(nav.getByRole("link")).toHaveCount(5);
    await expect(nav.locator('[aria-current="page"]')).toHaveCount(1);
    await expect(nav.locator('[aria-current="page"]')).toContainText("Now");
    await expect(nav.locator("[aria-pressed]")).toHaveCount(0);
    await expect(nav.getByRole("button")).toHaveCount(0);
    await expect(nav.getByRole("link", { name: "Approvals 16" })).toHaveCount(1);
    // 36 high, radius 18, the open one white on ink.
    for (const link of await nav.getByRole("link").all()) {
      expect(await link.evaluate((el) => ({ h: el.getBoundingClientRect().height, r: getComputedStyle(el).borderTopLeftRadius }))).toEqual({ h: 36, r: "18px" });
    }
    await expect(nav.getByRole("link", { name: "Now 3" })).toHaveCSS("background-color", "rgb(11, 11, 14)");
    await expect(nav.getByRole("link", { name: "Now 3" })).toHaveCSS("color", "rgb(255, 255, 255)");
    await expect(nav.getByRole("link", { name: "Rules" })).toHaveCSS("background-color", "rgb(255, 255, 255)");
    await expectTabOrder(page, "nav", ["Now3", "Approvals16", "Sites and sign-ins", "Rules", "History"]);
    expect(blocked).toEqual([]);
  });

  test("hover greys an idle pill; the open pill keeps its ink fill under the pointer and while pressed", async ({ page }) => {
    await open(page, "shells-pill-nav-browser");
    const nav = page.getByRole("navigation", { name: "Browser pages" });
    await nav.getByRole("link", { name: "Rules" }).hover();
    await expect(nav.getByRole("link", { name: "Rules" })).toHaveCSS("background-color", "rgb(244, 244, 246)");
    const now = nav.getByRole("link", { name: "Now 3" });
    await now.hover();
    await expect(now).toHaveCSS("background-color", "rgb(11, 11, 14)");
    await page.mouse.down();
    await expect(now).toHaveCSS("background-color", "rgb(11, 11, 14)");
    expect(await now.evaluate((el) => getComputedStyle(el).transform)).toBe("none");
    await page.mouse.up();
  });
});
