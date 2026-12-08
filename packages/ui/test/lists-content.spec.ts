import { type Page, expect, test } from "@playwright/test";
import { allStories, assertSingleRoot, blockRemote, viewports } from "./helpers.ts";

// Interaction and semantics tests for coverage task C2, lists family: breadcrumb, channel list, message row,
// divider. The pixel checks are in visual.spec.ts (stories "lists-breadcrumb-*", "lists-channel-*",
// "lists-message-*", "lists-divider-*").

const all = (await allStories()).filter((s) => /^lists-(breadcrumb|channel|message|divider)/.test(s.id));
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
  return blocked;
}

const style = (page: Page, selector: string, props: string[]) =>
  page.locator(selector).first().evaluate((el, names) => {
    const cs = getComputedStyle(el);
    return Object.fromEntries(names.map((n) => [n, cs.getPropertyValue(n)]));
  }, props);

test.describe("breadcrumb", () => {
  test("is a named navigation with an ordered list of links, and the separators are hidden", async ({ page }) => {
    const blocked = await open(page, "lists-breadcrumb-trail");
    const nav = page.getByRole("navigation", { name: "Breadcrumb" });
    await expect(nav).toHaveCount(1);
    await expect(nav.locator("ol")).toHaveCount(1);
    await expect(nav.getByRole("listitem")).toHaveCount(2);
    await expect(nav.getByRole("link")).toHaveText(["Entrepreneurs", "Applications"]);
    // Every link is followed by a "/" that no screen reader reads.
    const seps = nav.locator('[aria-hidden="true"]');
    await expect(seps).toHaveText(["/", "/"]);
    // The accessible names of the items hold no slash.
    const items = await nav.getByRole("listitem").evaluateAll((els) => els.map((e) => e.querySelector("a")?.textContent));
    expect(items).toEqual(["Entrepreneurs", "Applications"]);
    expect(blocked).toEqual([]);
  });

  test("the page on screen is the last item: plain text, aria-current page, no separator after it", async ({ page }) => {
    await open(page, "lists-breadcrumb-current");
    const nav = page.getByRole("navigation", { name: "Breadcrumb" });
    await expect(nav.getByRole("link")).toHaveText(["Agents"]);
    const current = nav.locator('[aria-current="page"]');
    await expect(current).toHaveText("Designer");
    await expect(nav.locator('[aria-hidden="true"]')).toHaveText(["/"]);
    // The current page is not a link and not a tab stop.
    await expect(nav.getByRole("link", { name: "Designer" })).toHaveCount(0);
  });

  test("links are reached by Tab in order, show the focus ring and follow on Enter", async ({ page }) => {
    await open(page, "lists-breadcrumb-three");
    const links = page.getByRole("navigation", { name: "Breadcrumb" }).getByRole("link");
    await page.keyboard.press("Tab");
    await expect(links.nth(0)).toBeFocused();
    expect(await style(page, "a:focus-visible", ["outline-style", "outline-width"])).toEqual({ "outline-style": "solid", "outline-width": "3px" });
    await page.keyboard.press("Tab");
    await expect(links.nth(1)).toBeFocused();
    await page.keyboard.press("Enter");
    await expect.poll(() => new URL(page.url()).hash).toBe("#designer");
  });

  test("a link is 14 bold muted with no underline, as the trail text", async ({ page }) => {
    await open(page, "lists-breadcrumb-trail");
    const look = await style(page, "nav a", ["font-size", "font-weight", "color", "text-decoration-line"]);
    expect(look).toEqual({ "font-size": "14px", "font-weight": "700", color: "rgb(75, 75, 84)", "text-decoration-line": "none" });
  });
});

test.describe("channel list", () => {
  test("is a navigation of links, with the current channel marked and counts said once in the name", async ({ page }) => {
    const blocked = await open(page, "lists-channel-sidebar");
    const nav = page.getByRole("navigation", { name: "Channels" });
    await expect(nav).toHaveCount(1);
    // The count is part of the link's name, once ("today, 2"), and is not a second stop.
    await expect(nav.getByRole("link", { name: "today, 2", exact: true })).toHaveCount(1);
    await expect(nav.getByRole("link", { name: "Threads waiting for you, 4", exact: true })).toHaveCount(1);
    await expect(nav.getByRole("link", { name: "outreach", exact: true })).toHaveCount(1);
    const current = nav.locator('a[aria-current="page"]');
    await expect(current).toHaveCount(1);
    await expect(current).toHaveAccessibleName("previews, 3");
    // Agent rows say the status in words, not only by the dot's colour.
    await expect(nav.getByRole("link", { name: "Scout Online" })).toHaveCount(1);
    await expect(nav.getByRole("link", { name: "Messenger Standing by" })).toHaveCount(1);
    // The groups are lists named by their heading.
    await expect(nav.getByRole("list", { name: "Agents" }).getByRole("link")).toHaveCount(2);
    await expect(nav.getByRole("list", { name: "People" }).getByRole("link")).toHaveCount(1);
    expect(blocked).toEqual([]);
  });

  test("the person row is named by the person, not by the initials drawn beside it", async ({ page }) => {
    await open(page, "lists-channel-person");
    await expect(page.getByRole("link")).toHaveAccessibleName("Edmund M.");
  });

  test("the # and the portraits are decoration: no image and no hash in any name", async ({ page }) => {
    await open(page, "lists-channel-sidebar");
    const links = page.getByRole("navigation", { name: "Channels" }).getByRole("link");
    const count = await links.count();
    expect(count).toBe(7);
    for (let i = 0; i < count; i++) await expect(links.nth(i)).not.toHaveAccessibleName(/#/);
    // The only images are the status dots.
    const roles = await page.locator("nav [role='img']").evaluateAll((els) => els.map((e) => e.getAttribute("aria-label")));
    expect(roles).toEqual(["Online", "Standing by"]);
  });

  test("every link is a tab stop in reading order and Enter follows it", async ({ page }) => {
    await open(page, "lists-channel-sidebar");
    const order = ["#threads", "#today", "#outreach", "#previews", "#scout", "#messenger", "#edmund"];
    for (const href of order) {
      await page.keyboard.press("Tab");
      await expect(page.locator(":focus")).toHaveAttribute("href", href);
    }
    await page.keyboard.press("Shift+Tab");
    await page.keyboard.press("Shift+Tab");
    await expect(page.locator(":focus")).toHaveAttribute("href", "#scout");
    await page.keyboard.press("Enter");
    await expect.poll(() => new URL(page.url()).hash).toBe("#scout");
  });

  test("the focus ring is 3px and sits outside the row", async ({ page }) => {
    await open(page, "lists-channel-sidebar");
    await page.keyboard.press("Tab");
    expect(await style(page, "a:focus-visible", ["outline-style", "outline-width", "outline-offset"])).toEqual({
      "outline-style": "solid",
      "outline-width": "3px",
      "outline-offset": "3px",
    });
  });

  test("row sizes: 34 channels, 36 agents and people, the summary 38 inside a 1px box, the count pill 22", async ({ page }) => {
    await open(page, "lists-channel-sidebar");
    const heights = await page.locator("nav a").evaluateAll((els) => els.map((e) => e.getBoundingClientRect().height));
    // summary (38 + 2 border), today, outreach, previews, Scout, Messenger, Edmund
    expect(heights).toEqual([40, 34, 34, 34, 36, 36, 36]);
    const pill = await page.locator(".ss-count").first().evaluate((e) => {
      const r = e.getBoundingClientRect();
      return { h: r.height, w: r.width, font: getComputedStyle(e).fontSize };
    });
    // Count pills are 22 high and 12px, like the nav's. The board's own 20 and 11 pills move to this in board batch 2.
    expect(pill).toMatchObject({ h: 22, font: "12px" });
    expect(pill.w).toBeGreaterThanOrEqual(22);
  });

  test("selected row: peach, bold name; read rows are medium weight; unread rows are bold", async ({ page }) => {
    await open(page, "lists-channel-sidebar");
    const look = (name: string) =>
      page.getByRole("link", { name }).evaluate((e) => {
        const cs = getComputedStyle(e);
        return { background: cs.backgroundColor, weight: cs.fontWeight };
      });
    expect(await look("previews, 3")).toEqual({ background: "rgb(255, 241, 231)", weight: "700" });
    expect(await look("today, 2")).toEqual({ background: "rgba(0, 0, 0, 0)", weight: "700" });
    expect(await look("outreach")).toEqual({ background: "rgba(0, 0, 0, 0)", weight: "500" });
  });

  test("the summary row is boxed with a soft red count", async ({ page }) => {
    await open(page, "lists-channel-summary");
    const row = page.getByRole("link", { name: "Threads waiting for you, 4" });
    const box = await row.evaluate((e) => {
      const cs = getComputedStyle(e);
      return { border: cs.borderTopWidth, color: cs.borderTopColor, weight: cs.fontWeight };
    });
    expect(box).toEqual({ border: "1px", color: "rgb(226, 226, 231)", weight: "700" });
    const badge = await page.locator(".ss-badge").evaluate((e) => getComputedStyle(e).backgroundColor);
    expect(badge).toBe("rgb(253, 236, 236)");
  });

  test("the group label sits in a 39 high box and is drawn in capitals", async ({ page }) => {
    await open(page, "lists-channel-group-label");
    const box = await page.locator(".ss-channel-group__label").evaluate((e) => e.getBoundingClientRect().height);
    expect(box).toBe(39);
    expect(await page.locator(".ss-channel-group__text").evaluate((e) => getComputedStyle(e).textTransform)).toBe("uppercase");
  });
});

test.describe("message row", () => {
  test("each message is one article named by its author and time, in a log", async ({ page }) => {
    const blocked = await open(page, "lists-message-live-thread");
    const log = page.getByRole("log", { name: "previews" });
    await expect(log).toHaveCount(1);
    await expect(log.getByRole("article")).toHaveCount(2);
    await expect(log.getByRole("article", { name: "Scout 08:45" })).toHaveCount(1);
    await expect(log.getByRole("article", { name: "Designer 09:01" })).toHaveCount(1);
    // The portraits are decoration: the author's name is written beside them.
    await expect(log.getByRole("img")).toHaveCount(0);
    await expect(log.locator("time").first()).toHaveAttribute("datetime", "2026-12-08T08:45");
    expect(blocked).toEqual([]);
  });

  test("the replies link is its own stop, named by its count", async ({ page }) => {
    await open(page, "lists-message-live-thread");
    const links = page.getByRole("log").getByRole("link");
    await expect(links).toHaveText(["1 reply", "4 replies"]);
    await page.keyboard.press("Tab");
    await expect(links.nth(0)).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(links.nth(1)).toBeFocused();
    // The link is inside the article, which is not itself a tab stop.
    expect(await page.locator("article").first().getAttribute("tabindex")).toBeNull();
    await page.keyboard.press("Enter");
    await expect.poll(() => new URL(page.url()).hash).toBe("#reply-many");
  });

  test("the needs you row is peach with an accent hairline; the others have a transparent border", async ({ page }) => {
    await open(page, "lists-message-live-thread");
    const look = (name: string) =>
      page.getByRole("article", { name }).evaluate((e) => {
        const cs = getComputedStyle(e);
        return { background: cs.backgroundColor, border: cs.borderTopColor, padding: cs.paddingLeft, radius: cs.borderTopLeftRadius };
      });
    expect(await look("Designer 09:01")).toEqual({ background: "rgb(255, 241, 231)", border: "rgb(255, 210, 176)", padding: "14px", radius: "12px" });
    expect(await look("Scout 08:45")).toEqual({ background: "rgba(0, 0, 0, 0)", border: "rgba(0, 0, 0, 0)", padding: "12px", radius: "12px" });
  });

  test("the day label is a neutral badge centred in the thread", async ({ page }) => {
    await open(page, "lists-message-live-thread");
    const day = page.locator(".ss-message-day");
    await expect(day).toHaveText("Today");
    const [dayBox, logBox] = await Promise.all([day.locator(".ss-badge").boundingBox(), page.getByRole("log").boundingBox()]);
    expect((dayBox?.x ?? 0) + (dayBox?.width ?? 0) / 2).toBeCloseTo((logBox?.x ?? 0) + (logBox?.width ?? 0) / 2, 0);
  });

  test("a question with buttons keeps them as their own stops, in order", async ({ page }) => {
    await open(page, "lists-message-question");
    await page.keyboard.press("Tab");
    await expect(page.getByRole("link", { name: "Approve" })).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(page.getByRole("link", { name: "Look first" })).toBeFocused();
    await expect(page.getByRole("article", { name: "Designer 09:44" })).toHaveCount(1);
  });
});

test.describe("divider", () => {
  test("is decoration (not a separator in the accessibility tree), one pixel high across the column, in the hairline colour", async ({ page }) => {
    await open(page, "lists-divider-client-invoice");
    // Decoration: hidden from the accessibility tree, so it is not announced as a separator.
    await expect(page.getByRole("separator")).toHaveCount(0);
    const rule = page.locator("hr.ss-divider");
    await expect(rule).toHaveAttribute("aria-hidden", "true");
    const look = await rule.evaluate((e) => {
      const r = e.getBoundingClientRect();
      return { h: r.height, w: r.width, bg: getComputedStyle(e).backgroundColor, border: getComputedStyle(e).borderTopWidth };
    });
    expect(look).toEqual({ h: 1, w: 316, bg: "rgb(226, 226, 231)", border: "0px" });
  });
});
