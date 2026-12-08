import { expect, test } from "@playwright/test";
import type { Page } from "@playwright/test";
import { allStories, assertSingleRoot, blockRemote, viewports } from "./helpers.ts";

// Interaction tests for the surfaces family (inventory 2.12). Visual and focus checks for the same stories run
// in visual.spec.ts and interaction.spec.ts. Only `surfaces-` stories are used here.

const all = (await allStories()).filter((s) => s.id.startsWith("surfaces-"));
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
  return { blocked };
}

const activeId = (page: Page) => page.evaluate(() => document.activeElement?.id ?? "");
const insideDialog = (page: Page) =>
  page.evaluate(() => !!document.activeElement?.closest('[role="dialog"]'));
const closed = (page: Page) =>
  page.evaluate(() => (window as unknown as { __ssModal?: { closed: number } }).__ssModal?.closed ?? 0);

for (const id of ["surfaces-live-modal-admin", "surfaces-live-modal-phone"]) {
  test.describe(`modal: ${id}`, () => {
    test("is a labelled modal dialog, and not there while closed", async ({ page }) => {
      const { blocked } = await open(page, id);
      await expect(page.getByRole("dialog")).toHaveCount(0);
      await page.locator("#opener").click();
      const dialog = page.getByRole("dialog", { name: "Add a business" });
      await expect(dialog).toBeVisible();
      await expect(dialog).toHaveAttribute("aria-modal", "true");
      // The name comes from the visible title through aria-labelledby, not from a copy of the text.
      const labelledBy = await dialog.getAttribute("aria-labelledby");
      expect(labelledBy).toBeTruthy();
      await expect(page.locator(`[id="${labelledBy}"]`)).toHaveText("Add a business");
      expect(blocked).toEqual([]);
    });

    test("focus moves in on open, Escape closes, focus returns to the opener", async ({ page }) => {
      await open(page, id);
      await page.locator("#opener").focus();
      await page.keyboard.press("Enter");
      await expect(page.getByRole("dialog")).toBeVisible();
      expect(await insideDialog(page), "focus is inside the dialog").toBe(true);
      await page.keyboard.press("Escape");
      await expect(page.getByRole("dialog")).toHaveCount(0);
      expect(await activeId(page), "focus is back on the opener").toBe("opener");
      expect(await closed(page)).toBe(1);
    });

    test("the page behind is inert: not reachable by Tab, pointer or screen reader", async ({ page }) => {
      await open(page, id);
      await page.locator("#opener").click();
      await expect(page.getByRole("dialog")).toBeVisible();
      // Every control of the page behind sits under an inert ancestor.
      const inert = await page.evaluate(() =>
        ["before", "opener", "after"].map((n) => !!document.getElementById(n)?.closest("[inert]")),
      );
      expect(inert).toEqual([true, true, true]);
      // Tab many times, forwards and back: focus never leaves the dialog.
      for (let i = 0; i < 8; i++) {
        await page.keyboard.press("Tab");
        expect(await insideDialog(page), `after Tab ${i + 1}`).toBe(true);
      }
      for (let i = 0; i < 8; i++) {
        await page.keyboard.press("Shift+Tab");
        expect(await insideDialog(page), `after Shift+Tab ${i + 1}`).toBe(true);
      }
      // The page's own buttons are hidden from the accessibility tree.
      await expect(page.getByRole("button", { name: "Before" })).toHaveCount(0);
    });

    test("the page is usable again after it closes", async ({ page }) => {
      await open(page, id);
      await page.locator("#opener").click();
      await page.keyboard.press("Escape");
      const inert = await page.evaluate(() =>
        ["before", "opener", "after"].map((n) => !!document.getElementById(n)?.closest("[inert]")),
      );
      expect(inert).toEqual([false, false, false]);
      await page.locator("#opener").click();
      await expect(page.getByRole("dialog")).toBeVisible();
    });

    test("a press on the overlay closes it, a press inside does not", async ({ page }) => {
      await open(page, id);
      await page.locator("#opener").click();
      await page.locator("#blurb").click();
      await expect(page.getByRole("dialog")).toBeVisible();
      const box = await page.getByRole("dialog").boundingBox();
      if (!box) throw new Error("no box");
      // Just above the dialog (admin) or at its top edge row of the scrim (phone) is the overlay.
      await page.mouse.click(2, 2);
      await expect(page.getByRole("dialog")).toHaveCount(0);
      expect(await activeId(page)).toBe("opener");
    });
  });
}

test("the phone sheet has a Close control that closes it", async ({ page }) => {
  await open(page, "surfaces-live-modal-phone");
  await page.locator("#opener").click();
  await page.getByRole("button", { name: "Close" }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(await activeId(page)).toBe("opener");
});

test.describe("notice", () => {
  test("every tone says what it is in words, not only in colour", async ({ page }) => {
    await open(page, "surfaces-notice-tones");
    const notices = page.locator(".ss-notice");
    await expect(notices).toHaveCount(4);
    const lead: Record<string, string> = {
      danger: "Problem:",
      attention: "Heads up:",
      success: "Done:",
      info: "Note:",
    };
    for (const [tone, text] of Object.entries(lead)) {
      const notice = page.locator(`.ss-notice[data-tone="${tone}"]`);
      // The words are in the text a screen reader reads, and a visible-colour-only tone would have none.
      expect(await notice.evaluate((el) => el.textContent), tone).toContain(text);
    }
  });

  test("danger interrupts, the other tones wait", async ({ page }) => {
    await open(page, "surfaces-notice-tones");
    await expect(page.locator('.ss-notice[data-tone="danger"]')).toHaveAttribute("role", "alert");
    for (const tone of ["attention", "success", "info"]) {
      await expect(page.locator(`.ss-notice[data-tone="${tone}"]`)).toHaveAttribute("role", "status");
    }
  });

  test("the hidden words take no room: the box is as tall as its text", async ({ page }) => {
    await open(page, "surfaces-notice-tones");
    const lead = page.locator('.ss-notice[data-tone="attention"] .ss-notice__lead');
    const box = await lead.boundingBox();
    expect(box?.width ?? 0).toBeLessThanOrEqual(1);
    expect(box?.height ?? 0).toBeLessThanOrEqual(1);
  });
});

test.describe("stat tile", () => {
  test("a label and its value are read as a pair", async ({ page }) => {
    await open(page, "surfaces-stat-tile");
    const tile = page.locator("dl.ss-stat-tile");
    await expect(tile.locator("dt")).toHaveText("Pays a month");
    await expect(tile.locator("dd").first()).toHaveText("R1,000");
  });
});

test.describe("lane and cards", () => {
  test("a lane is named by its title and its cards are links", async ({ page }) => {
    await open(page, "surfaces-lane");
    await expect(page.getByRole("region", { name: "Next to send" })).toHaveCount(1);
    await expect(page.getByRole("link", { name: /Sunrise Upholstery/ })).toHaveAttribute("href", "#a");
    await page.keyboard.press("Tab");
    await expect(page.getByRole("link", { name: /Sunrise Upholstery/ })).toBeFocused();
  });

  test("a card with a title is named by it", async ({ page }) => {
    await open(page, "surfaces-card-section");
    await expect(page.getByRole("region", { name: "Quick actions" })).toHaveCount(1);
  });
});

test.describe("empty state", () => {
  test("has a heading and a reachable action", async ({ page }) => {
    await open(page, "surfaces-empty-calls");
    await expect(page.getByRole("heading", { name: "No calls right now" })).toBeVisible();
    await page.keyboard.press("Tab");
    await expect(page.getByRole("link", { name: "Bring in a business" })).toBeFocused();
  });
});
