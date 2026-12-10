import { type Page, expect, test } from "@playwright/test";
import { flexWidths } from "../gallery/stories/lists.kit.tsx";
import { allStories, assertSingleRoot, blockRemote, byIdFrom, everyStory, familySelected, viewports } from "./helpers.ts";

// A run narrowed to other story files (SS_STORY_FILES) has nothing to say about this family.
test.skip(!(await familySelected("lists.stories.tsx")), "lists.stories.tsx is not in this run");

// Interaction and semantics tests for the lists and text family (inventory 2.13 to 2.15). The pixel checks are in
// visual.spec.ts (stories "lists-*"), the focus ring checks in interaction.spec.ts.

const all = (await allStories()).filter((s) => s.id.startsWith("lists-"));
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

const calls = (page: Page) => page.evaluate(() => (window as unknown as { __ssCalls?: string[] }).__ssCalls ?? []);

test.describe("table", () => {
  test("row action buttons are reached by Tab row by row, left to right", async ({ page }) => {
    const blocked = await open(page, "lists-live-table");
    const seen: string[] = [];
    for (let i = 0; i < 6; i++) {
      await page.keyboard.press("Tab");
      seen.push(await page.evaluate(() => document.activeElement?.textContent ?? ""));
    }
    expect(seen).toEqual([
      "Open Zodwa Hair Studio",
      "Message Zodwa Hair Studio",
      "Open Royal Furniture Repair",
      "Message Royal Furniture Repair",
      "Open Bravo Upholstery",
      "Message Bravo Upholstery",
    ]);
    // One more Tab leaves the table: nothing inside it is focused any more.
    await page.keyboard.press("Tab");
    expect(await page.evaluate(() => document.querySelector("[data-story]")?.contains(document.activeElement))).toBe(false);
    expect(blocked).toEqual([]);
  });

  test("a row action fires on click, Enter and Space", async ({ page }) => {
    await open(page, "lists-live-table");
    await page.getByRole("button", { name: "Open Royal Furniture Repair" }).click();
    await page.getByRole("button", { name: "Message Bravo Upholstery" }).focus();
    await page.keyboard.press("Enter");
    await page.keyboard.press("Space");
    expect(await calls(page)).toEqual([
      "open-royal",
      "message-bravo",
      "message-bravo",
    ]);
  });

  test("real table semantics: table, column headers with scope, row headers", async ({ page }) => {
    await open(page, "lists-live-table");
    const table = page.getByRole("table", { name: "Live jobs" });
    await expect(table).toBeVisible();
    // Four header cells, all columnheaders; two have their text kept for screen readers only.
    await expect(table.getByRole("columnheader")).toHaveCount(4);
    const scopes = await table.locator("thead th").evaluateAll((els) => els.map((e) => e.getAttribute("scope")));
    expect(scopes).toEqual(["col", "col", "col", "col"]);
    await expect(table.getByRole("columnheader", { name: "Open" })).toHaveCount(1);
    await expect(table.getByRole("columnheader", { name: "Message" })).toHaveCount(1);
    // The hidden header texts are not drawn: no box of their own.
    const hidden = await table.locator("thead th .ss-table__sr-only").first().evaluate((el) => {
      const r = el.getBoundingClientRect();
      return { w: r.width, h: r.height };
    });
    expect(hidden.w).toBeLessThanOrEqual(1);
    expect(hidden.h).toBeLessThanOrEqual(1);
    // The business name is the row header of each row.
    await expect(table.getByRole("rowheader")).toHaveCount(3);
    const rowScopes = await table.locator("tbody th").evaluateAll((els) => els.map((e) => e.getAttribute("scope")));
    expect(rowScopes).toEqual(["row", "row", "row"]);
    await expect(table.locator("tbody tr")).toHaveCount(3);
  });

  test("a decorative row is hidden from the accessibility tree, the other rows are not", async ({ page }) => {
    await open(page, "lists-live-table-decorative-row");
    const table = page.getByRole("table", { name: "Tools by agent" });
    await expect(table.locator("tbody tr")).toHaveCount(2);
    await expect(table.locator("tbody tr").first()).toHaveAttribute("aria-hidden", "true");
    await expect(table.locator("tbody tr").nth(1)).not.toHaveAttribute("aria-hidden");
    // The tree holds the header row and the one real row: the names row is not a row, nor its words a row header.
    await expect(table.getByRole("row")).toHaveCount(2);
    await expect(table.getByRole("rowheader")).toHaveCount(1);
    await expect(table.getByRole("rowheader", { name: "Search Google Maps" })).toHaveCount(1);
  });

  test("the table scrolls inside its own box instead of widening the page", async ({ page }) => {
    await open(page, "lists-live-table");
    const wrap = page.locator("[data-story] > *").first();
    expect(await wrap.evaluate((el) => getComputedStyle(el).overflowX)).toBe("auto");
    expect(await wrap.evaluate((el) => el.querySelector("table")?.tagName)).toBe("TABLE");
  });

  test("the cohort heat map is a table with column and row headers", async ({ page }) => {
    await open(page, "lists-heatmap-cohorts");
    const table = page.getByRole("table", { name: "Still paying, by the month they joined" });
    await expect(table.getByRole("columnheader")).toHaveCount(8);
    await expect(table.getByRole("rowheader")).toHaveCount(6);
    await expect(table.getByRole("rowheader", { name: "July" })).toHaveCount(1);
    // Cells that hold a value say it in text, not by colour alone.
    await expect(table.getByRole("cell", { name: "75%" })).toHaveCount(3);
  });
});

test.describe("list row", () => {
  test.use({ viewport: viewports.phone, deviceScaleFactor: 1 });

  test("Enter and click follow an enabled row, a disabled one stays inert", async ({ page }) => {
    const blocked = await open(page, "lists-live-list-row");
    const enabled = page.getByRole("link", { name: /Who can sign in/ });
    await page.keyboard.press("Tab");
    await expect(enabled).toBeFocused();
    await page.keyboard.press("Enter");
    await enabled.click();
    expect(await calls(page)).toEqual(["lists-live-list-row", "lists-live-list-row"]);
    // The disabled row has no href, but it is a dimmed link for assistive technology and a tab stop: Enter and a click do nothing.
    const disabled = page.getByRole("link", { name: /The terms/, disabled: true });
    await expect(disabled).toHaveCount(1);
    await expect(disabled).not.toHaveAttribute("href", /.*/);
    await page.keyboard.press("Tab");
    await expect(disabled).toBeFocused();
    await page.keyboard.press("Enter");
    await disabled.click({ force: true });
    expect(await calls(page)).toEqual(["lists-live-list-row", "lists-live-list-row"]);
    expect(blocked).toEqual([]);
  });

  test("the icon and the chevron are decorative: the row is named by its text", async ({ page }) => {
    await open(page, "lists-live-list-row");
    await expect(page.getByRole("link", { name: "Who can sign in You and 1 other person" })).toHaveCount(1);
    expect(await page.locator("[data-story] svg:not([aria-hidden='true'])").count()).toBe(0);
  });

  test("a list row is at least 44 high", async ({ page }) => {
    await open(page, "lists-live-list-row");
    const box = await page.getByRole("link", { name: /Who can sign in/ }).boundingBox();
    expect(box?.height ?? 0).toBeGreaterThanOrEqual(44);
  });
});

// Every story that shows a disabled control: clicking it and pressing Enter or Space does nothing.
const disabledStories = all.filter((s) => s.disabled);

for (const surface of ["admin", "phone"] as const) {
  test.describe(`lists disabled ${surface}`, () => {
    test.use({ viewport: viewports[surface], deviceScaleFactor: 1 });

    for (const story of disabledStories.filter((s) => s.surface === surface)) {
      test(`disabled does not fire: ${story.id}`, async ({ page }) => {
        const blocked = await open(page, story.id);
        const controls = page.locator('[data-story] [aria-disabled="true"]');
        const count = await controls.count();
        expect(count, "a disabled story must contain a disabled control").toBeGreaterThan(0);
        for (let i = 0; i < count; i++) {
          const control = controls.nth(i);
          // Playwright waits forever for an aria-disabled element to become "enabled": force the click through.
          await control.click({ force: true });
          await control.focus();
          await page.keyboard.press("Enter");
          await page.keyboard.press("Space");
        }
        expect(await calls(page)).toEqual([]);
        expect(blocked).toEqual([]);
      });
    }
  });
}

test.describe("list row states", () => {
  test.use({ viewport: viewports.phone, deviceScaleFactor: 1 });

  test("hover and press are drawn only for an enabled row", async ({ page }) => {
    await open(page, "lists-list-row-phone-default");
    const row = page.getByRole("link", { name: "Terms" });
    const look = () => row.evaluate((el) => getComputedStyle(el).backgroundColor);
    expect(await look()).toBe("rgba(0, 0, 0, 0)");
    await row.hover();
    expect(await look()).toBe("rgb(244, 244, 246)");
    await open(page, "lists-list-row-phone-disabled");
    const disabled = page.locator('[aria-disabled="true"]');
    await disabled.hover({ force: true });
    expect(await disabled.evaluate((el) => getComputedStyle(el).backgroundColor)).toBe("rgba(0, 0, 0, 0)");
  });

  test("hover looks are inside a hover media query so a tap does not stick", async ({ page }) => {
    await open(page, "lists-list-row-phone-default");
    const hoverRules = await page.evaluate(() => {
      const out: string[] = [];
      const walk = (rules: CSSRuleList, inHover: boolean) => {
        for (const rule of Array.from(rules)) {
          if (rule instanceof CSSMediaRule) walk(rule.cssRules, inHover || rule.conditionText.includes("hover: hover"));
          else if (rule instanceof CSSStyleRule && rule.selectorText.includes(":hover") && rule.selectorText.includes("ss-list-row"))
            out.push(`${inHover ? "inside" : "outside"} ${rule.selectorText}`);
        }
      };
      for (const sheet of Array.from(document.styleSheets)) walk(sheet.cssRules, false);
      return out;
    });
    expect(hoverRules.length).toBeGreaterThan(0);
    expect(hoverRules.filter((r) => r.startsWith("outside"))).toEqual([]);
  });
});

test.describe("headings", () => {
  test("PageTitle is the h1 and SectionTitle the h2", async ({ page }) => {
    await open(page, "lists-live-headings");
    await expect(page.getByRole("heading", { level: 1 })).toHaveCount(1);
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("Agents");
    await expect(page.getByRole("heading", { level: 2 })).toHaveCount(2);
    const tags = await page.locator("[data-story] h1, [data-story] h2").evaluateAll((els) => els.map((e) => e.tagName));
    expect(tags).toEqual(["H1", "H2", "H2"]);
  });

  test("the corrected scale: admin h1 28/34, h2 18/24, phone h1 26/32, all bold with no margin", async ({ page }) => {
    await open(page, "lists-live-headings");
    const read = (selector: string) =>
      page.locator(selector).first().evaluate((el) => {
        const s = getComputedStyle(el);
        return {
          size: s.fontSize,
          lineHeight: s.lineHeight,
          weight: s.fontWeight,
          tracking: s.letterSpacing,
          margin: s.margin,
        };
      });
    expect(await read("[data-story] h1")).toEqual({
      size: "28px",
      lineHeight: "34px",
      weight: "700",
      tracking: "-0.28px",
      margin: "0px",
    });
    expect(await read("[data-story] h2")).toEqual({
      size: "18px",
      lineHeight: "24px",
      weight: "700",
      tracking: "normal",
      margin: "0px",
    });
    await open(page, "lists-title-page-phone");
    expect(await read("[data-story] h1")).toEqual({
      size: "26px",
      lineHeight: "32px",
      weight: "700",
      tracking: "-0.26px",
      margin: "0px",
    });
  });
});

test.describe("chat bubbles", () => {
  test("mine sits on the right, theirs on the left, with the sender in the accessible text", async ({ page }) => {
    await open(page, "lists-live-chat");
    const bubbles = page.locator('[data-story] [role="log"] > *');
    await expect(bubbles).toHaveCount(4);
    const geometry = await bubbles.evaluateAll((els) =>
      els.map((e) => {
        const r = e.getBoundingClientRect();
        return { from: e.getAttribute("data-from"), left: r.left, right: r.right, width: r.width };
      }),
    );
    const log = await page.locator('[data-story] [role="log"]').evaluate((el) => el.getBoundingClientRect());
    expect(geometry.map((g) => g.from)).toEqual(["me", "them", "agent", "me"]);
    for (const g of geometry) {
      if (g.from === "me") expect(g.right).toBeCloseTo(log.right, 0);
      else expect(g.left).toBeCloseTo(log.left, 0);
    }
    // A bubble without a visible label says who spoke to a screen reader; one with a label shows it instead.
    await expect(bubbles.nth(0)).toContainText("You said");
    await expect(bubbles.nth(1)).toContainText("They said");
    await expect(bubbles.nth(2)).not.toContainText("said");
    await expect(bubbles.nth(2)).toContainText("Designer");
    await expect(bubbles.nth(3)).not.toContainText("said");
  });

  test("a long message stops at the max width and wraps, a short one keeps its text width", async ({ page }) => {
    await open(page, "lists-live-chat");
    const widths = await page
      .locator('[data-story] [role="log"] > *')
      .evaluateAll((els) => els.map((e) => e.getBoundingClientRect().width));
    const [short, long, , longMine] = widths;
    // Admin: 440 of text, 14 padding on each side, plus the 1px border on mine.
    expect(long).toBeCloseTo(440 + 28, 0);
    expect(longMine).toBeCloseTo(440 + 28 + 2, 0);
    expect(short).toBeLessThan(300);
  });

  test("the sender label is the first line of the bubble", async ({ page }) => {
    await open(page, "lists-live-chat");
    const label = page.locator('[data-story] [role="log"] > *').nth(2).locator(".ss-chat-bubble__label");
    await expect(label).toContainText("Designer");
    expect(await label.evaluate((el) => getComputedStyle(el).display)).toBe("block");
  });
});

test.describe("flexWidths", () => {
  test("gives the widths the boards measure for a row of two growing cards", () => {
    // admin Agent: `flex: 2 1 560px` next to `flex: 1 1 320px` in the 1144 column, 16 apart.
    expect(flexWidths(1144, 16, [{ grow: 2, basis: 560 }, { grow: 1, basis: 320 }])).toEqual([725.328125, 402.671875]);
  });

  test("throws when the bases do not fit, because the row would shrink or wrap", () => {
    expect(() => flexWidths(600, 16, [{ grow: 1, basis: 400 }, { grow: 1, basis: 400 }])).toThrow(/too narrow/);
    // Exactly full is fine: no free space, every item keeps its basis.
    expect(flexWidths(816, 16, [{ grow: 1, basis: 400 }, { grow: 1, basis: 400 }])).toEqual([400, 400]);
  });
});

test.describe("list row as a button", () => {
  test.use({ viewport: viewports.phone, deviceScaleFactor: 1 });

  test("a row without href is a button: Tab reaches it, Enter, Space and a click all fire", async ({ page }) => {
    const blocked = await open(page, "lists-live-list-row-button");
    const row = page.getByRole("button", { name: /Add a person/ });
    await expect(row).toHaveCount(1);
    await expect(row).not.toHaveAttribute("href", /.*/);
    expect(await row.evaluate((el) => el.tagName)).toBe("BUTTON");
    await page.keyboard.press("Tab");
    await expect(row).toBeFocused();
    await page.keyboard.press("Enter");
    await page.keyboard.press("Space");
    await row.click();
    expect(await calls(page)).toEqual(["lists-live-list-row-button", "lists-live-list-row-button", "lists-live-list-row-button"]);
    expect(blocked).toEqual([]);
  });

  test("the focus ring is the 3px orange ring", async ({ page }) => {
    await open(page, "lists-live-list-row-button");
    await page.keyboard.press("Tab");
    const ring = await page.locator(".ss-list-row").first().evaluate((el) => {
      const s = getComputedStyle(el);
      return { style: s.outlineStyle, width: s.outlineWidth, color: s.outlineColor, offset: s.outlineOffset };
    });
    expect(ring).toEqual({ style: "solid", width: "3px", color: "rgb(194, 80, 10)", offset: "3px" });
  });

  test("a disabled button row stays focusable, says it is disabled and does nothing", async ({ page }) => {
    await open(page, "lists-live-list-row-button");
    const disabled = page.locator('button[aria-disabled="true"]');
    await expect(disabled).toHaveCount(1);
    await page.keyboard.press("Tab");
    await page.keyboard.press("Tab");
    await expect(disabled).toBeFocused();
    await page.keyboard.press("Enter");
    await page.keyboard.press("Space");
    await disabled.click({ force: true });
    expect(await calls(page)).toEqual([]);
  });

  test("the icon and the chevron are decorative: the button is named by its text", async ({ page }) => {
    await open(page, "lists-live-list-row-button");
    await expect(page.getByRole("button", { name: "Add a person They sign in with their own number" })).toHaveCount(1);
    expect(await page.locator("[data-story] svg:not([aria-hidden='true'])").count()).toBe(0);
  });
});

test.describe("hairline row variants", () => {
  const style = async (page: Page, id: string, selector: string) => {
    await open(page, id);
    return page.locator(`[data-story] ${selector}`).first().evaluate((el) => {
      const s = getComputedStyle(el);
      return {
        tag: el.tagName,
        direction: s.flexDirection,
        wrap: s.flexWrap,
        align: s.alignItems,
        justify: s.justifyContent,
        gap: s.columnGap,
        paddingTop: s.paddingTop,
      };
    });
  };

  test("wrap: the pills drop under the label when the card is too narrow", async ({ page }) => {
    const row = await style(page, "lists-row-admin-wrap", ".ss-hairline-row");
    expect(row.wrap).toBe("wrap");
    const tops = await page
      .locator("[data-story] .ss-hairline-row > *")
      .evaluateAll((els) => els.map((e) => Math.round(e.getBoundingClientRect().top)));
    expect(tops[1]).toBeGreaterThan(tops[0] ?? 0);
  });

  test("gap 14 and wrap together", async ({ page }) => {
    const row = await style(page, "lists-row-admin-wrap-gap14", ".ss-hairline-row");
    expect(row).toMatchObject({ wrap: "wrap", gap: "14px", paddingTop: "10px" });
  });

  test("column: a title over its text, 2 apart", async ({ page }) => {
    const row = await style(page, "lists-row-phone-column", ".ss-hairline-row");
    expect(row).toMatchObject({ direction: "column", gap: "2px", align: "stretch", paddingTop: "12px" });
  });

  test("stretch: the children are as tall as the row", async ({ page }) => {
    const row = await style(page, "lists-row-admin-history", ".ss-hairline-row");
    expect(row.align).toBe("stretch");
  });

  test("link: the whole row is one link with a 12 padding on admin and the focus ring", async ({ page }) => {
    const row = await style(page, "lists-row-admin-link", ".ss-hairline-row");
    expect(row).toMatchObject({ tag: "A", paddingTop: "12px" });
    const link = page.getByRole("link", { name: /Corner Bakery/ });
    await expect(link).toHaveCount(1);
    await page.keyboard.press("Tab");
    await expect(link).toBeFocused();
    const ring = await link.evaluate((el) => {
      const s = getComputedStyle(el);
      return { style: s.outlineStyle, width: s.outlineWidth, color: s.outlineColor, offset: s.outlineOffset };
    });
    expect(ring).toEqual({ style: "solid", width: "3px", color: "rgb(194, 80, 10)", offset: "3px" });
  });
});

test.describe("chat bubble text for a screen reader", () => {
  test("the sender is set off from the message by a colon and a space, with and without a label", async ({ page }) => {
    await open(page, "lists-live-chat");
    const bubbles = page.locator('[data-story] [role="log"] > *');
    const text = await bubbles.evaluateAll((els) => els.map((e) => e.textContent ?? ""));
    expect(text[0]).toBe("You said: Short question from me");
    expect(text[1]?.startsWith("They said: Two of the three")).toBe(true);
    expect(text[2]).toBe("Designer: Short answer");
    expect(text[3]?.startsWith("You: Two of the three")).toBe(true);
  });

  test("the accessibility tree keeps the separator", async ({ page }) => {
    await open(page, "lists-live-chat");
    const tree = await page.locator('[data-story] [role="log"]').ariaSnapshot();
    expect(tree).toContain("You said: Short question from me");
    // The hidden separator is its own element, so the tree may put a space before the colon: "Designer : Short answer".
    expect(tree).toMatch(/Designer ?: Short answer/);
    expect(tree).not.toMatch(/You saidShort/);
    expect(tree).not.toMatch(/DesignerShort/);
  });
});

test.describe("chat message column with a time", () => {
  test.use({ viewport: viewports.phone, deviceScaleFactor: 1 });

  test("the time is a time element under the bubble, in a column at most 280 wide at the start or end", async ({ page }) => {
    await open(page, "lists-live-chat-time");
    const times = page.locator('[data-story] [role="log"] time');
    await expect(times).toHaveCount(2);
    await expect(times.nth(0)).toHaveAttribute("datetime", "2026-12-08T08:05");
    await expect(times.nth(1)).toHaveText("09:33");
    const columns = await page.locator('[data-story] [role="log"] > .ss-chat-message').evaluateAll((els) =>
      els.map((e) => {
        const r = e.getBoundingClientRect();
        const bubble = e.querySelector(".ss-chat-bubble")?.getBoundingClientRect();
        const time = e.querySelector("time")?.getBoundingClientRect();
        return { left: r.left, right: r.right, width: r.width, bubbleRight: bubble?.right, bubbleBottom: bubble?.bottom, timeTop: time?.top };
      }),
    );
    const log = await page.locator('[data-story] [role="log"]').evaluate((el) => el.getBoundingClientRect());
    const [them, me] = columns;
    // Theirs: starts the thread. Mine: ends it. The long message fills the whole 280 column.
    expect(them?.left).toBeCloseTo(log.left, 0);
    expect(me?.right).toBeCloseTo(log.right, 0);
    expect(me?.width).toBeCloseTo(280, 0);
    expect(them?.width).toBeLessThanOrEqual(280);
    // The bubble ends where the column ends, the time is 2 under it.
    expect(me?.bubbleRight).toBeCloseTo(me?.right ?? 0, 0);
    expect((me?.timeTop ?? 0) - (me?.bubbleBottom ?? 0)).toBeCloseTo(2, 0);
  });
});

test.describe("tick list semantics", () => {
  test("a real list with one item per line, and the tick is not read out", async ({ page }) => {
    const blocked = await open(page, "lists-tick-list-terms");
    const list = page.getByRole("list");
    await expect(list).toHaveCount(1);
    await expect(list.getByRole("listitem")).toHaveCount(9);
    await expect(list.getByRole("listitem").first()).toHaveText("You pay R500 a month, on the 25th. There is no setup fee.");
    // The ticks are decoration: aria-hidden, so a screen reader hears the sentences only.
    await expect(list.locator("svg[aria-hidden='true']")).toHaveCount(9);
    expect(blocked).toEqual([]);
  });
});
