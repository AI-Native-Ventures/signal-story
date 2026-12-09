import { expect, test } from "@playwright/test";
import { allStories, assertSingleRoot, blockRemote, byIdFrom, everyStory, familySelected, viewports } from "./helpers.ts";

// A run narrowed to other story files (SS_STORY_FILES) has nothing to say about this family.
test.skip(!(await familySelected("buttons.stories.tsx")), "buttons.stories.tsx is not in this run");

// Interaction tests for the buttons and links family (inventory 2.6 and 2.7). Visual and focus checks
// for the same stories run in visual.spec.ts and interaction.spec.ts.

const all = (await allStories()).filter((s) => s.id.startsWith("buttons-"));
const byId = byIdFrom(await everyStory());

type Clicks = { __ssClicks?: Record<string, number> };
const clicks = (page: import("@playwright/test").Page, id: string) =>
  page.evaluate((storyId) => (window as unknown as Clicks).__ssClicks?.[storyId] ?? 0, id);

async function open(page: import("@playwright/test").Page, id: string) {
  const story = byId(id);
  await page.setViewportSize(viewports[story.surface]);
  const blocked = await blockRemote(page);
  await page.goto(`/#${id}`);
  await page.locator("[data-story]").waitFor();
  await assertSingleRoot(page, id);
  await page.evaluate(() => document.fonts.ready);
  return { root: page.locator("[data-story] > *").first(), blocked };
}

test.describe("disabled", () => {
  for (const story of all.filter((s) => s.disabled)) {
    test(`click, Enter and Space do nothing: ${story.id}`, async ({ page }) => {
      const { root, blocked } = await open(page, story.id);
      await expect(root).toHaveAttribute("aria-disabled", "true");
      // Playwright treats aria-disabled as "not enabled" and waits; force the real mouse click anyway.
      await root.click({ force: true });
      await root.focus();
      await page.keyboard.press("Enter");
      await page.keyboard.press("Space");
      expect(await clicks(page, story.id), "onClick counter stays 0").toBe(0);
      expect(blocked).toEqual([]);
    });
  }

  test("a disabled button link has no href, an enabled one has", async ({ page }) => {
    const disabled = await open(page, "buttons-href-disabled");
    expect(await disabled.root.evaluate((el) => el.tagName)).toBe("A");
    await expect(disabled.root).not.toHaveAttribute("href", /.*/);
    const enabled = await open(page, "buttons-href-link");
    expect(await enabled.root.evaluate((el) => el.tagName)).toBe("A");
    await expect(enabled.root).toHaveAttribute("href", "#next");
  });
});

test.describe("keyboard", () => {
  for (const [id, keys] of [
    ["buttons-activate-button", ["Enter", "Space"]],
    ["buttons-activate-icon-button", ["Enter", "Space"]],
    ["buttons-activate-text-link", ["Enter"]],
    ["buttons-activate-row-link", ["Enter"]],
    ["buttons-activate-card-link", ["Enter"]],
  ] as const) {
    test(`${keys.join(" and ")} activate: ${id}`, async ({ page }) => {
      const { root } = await open(page, id);
      await page.keyboard.press("Tab");
      await expect(root).toBeFocused();
      let expected = 0;
      for (const key of keys) {
        await page.keyboard.press(key);
        expected += 1;
        expect(await clicks(page, id), `after ${key}`).toBe(expected);
      }
    });
  }
});

test.describe("loading", () => {
  for (const story of all.filter((s) => s.id.startsWith("buttons-loading-"))) {
    test(`keeps its box, sets aria-busy, ignores clicks: ${story.id}`, async ({ page }) => {
      const { root } = await open(page, story.id);
      await expect(root).not.toHaveAttribute("aria-busy", /.*/);
      const before = await root.boundingBox();
      await root.click();
      await expect(root).toHaveAttribute("aria-busy", "true");
      const after = await root.boundingBox();
      if (!before || !after) throw new Error("no box");
      expect(after.width, "width equals the non-loading width").toBeCloseTo(before.width, 2);
      expect(after.height, "height equals the non-loading height").toBeCloseTo(before.height, 2);
      await root.click();
      expect(await clicks(page, story.id), "a click while loading does nothing").toBe(1);
    });
  }
});

test.describe("targets and names", () => {
  for (const id of [
    "buttons-variant-icon-plain-44",
    "buttons-variant-icon-accent-48",
    "buttons-variant-icon-filled-44",
    "buttons-variant-icon-record-112",
  ]) {
    test(`phone icon button is at least 44 x 44: ${id}`, async ({ page }) => {
      const { root } = await open(page, id);
      const box = await root.boundingBox();
      if (!box) throw new Error("no box");
      expect(box.width).toBeGreaterThanOrEqual(44);
      expect(box.height).toBeGreaterThanOrEqual(44);
    });
  }

  test("an icon button is named by its label", async ({ page }) => {
    await open(page, "buttons-activate-icon-button");
    await expect(page.getByRole("button", { name: "Send" })).toHaveCount(1);
  });

  test("a loading button keeps its label for screen readers", async ({ page }) => {
    await open(page, "buttons-admin-button-quiet-loading");
    await expect(page.getByRole("button", { name: "Details" })).toHaveCount(1);
  });
});
