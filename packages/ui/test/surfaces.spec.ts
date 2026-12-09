import { expect, test } from "@playwright/test";
import type { Page } from "@playwright/test";
import { assertSingleRoot, blockRemote, byIdFrom, everyStory, familySelected, viewports } from "./helpers.ts";

// A run narrowed to other story files (SS_STORY_FILES) has nothing to say about this family.
test.skip(!(await familySelected("surfaces.stories.tsx")), "surfaces.stories.tsx is not in this run");

// Interaction tests for the surfaces family (inventory 2.12). Visual and focus checks for the same stories run
// in visual.spec.ts and interaction.spec.ts. Only `surfaces-` stories are used here.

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

// ---------------------------------------------------------------------------------------------------------
// Modal page lock and stack. The `surfaces-live-modal-lab` story puts four siblings next to the gallery root
// (`#pre-hidden` aria-hidden="true", `#pre-false` aria-hidden="false", `#pre-inert` inert, `#plain`) and has two
// modals, B opened from inside A. `window.__ssLab` closes or unmounts them from outside, as a parent would.

const LAB = "surfaces-live-modal-lab";
const SIBLINGS = ["pre-hidden", "pre-false", "pre-inert", "plain"] as const;

type Lab = {
  setA: (open: boolean) => void;
  setB: (open: boolean) => void;
  setMounted: (mounted: boolean) => void;
  closes: { a: number; b: number };
};

/** inert and aria-hidden of each sibling, as the page has them now. */
const siblings = (page: Page) =>
  page.evaluate((ids) => {
    const out: Record<string, { inert: boolean; ariaHidden: string | null }> = {};
    for (const id of ids) {
      const el = document.getElementById(id) as HTMLElement;
      out[id] = { inert: el.inert, ariaHidden: el.getAttribute("aria-hidden") };
    }
    return out;
  }, SIBLINGS);
const overflow = (page: Page) => page.evaluate(() => document.body.style.overflow);
const labCloses = (page: Page) =>
  page.evaluate(() => {
    const { closes } = (window as unknown as { __ssLab: Lab }).__ssLab;
    return { ...closes };
  });
const lab = (page: Page, call: "setA" | "setB" | "setMounted", value: boolean) =>
  page.evaluate(([c, v]) => (window as unknown as { __ssLab: Lab }).__ssLab[c as "setA"](v as boolean), [call, value] as const);
/** The title of the dialog that holds focus, "" when focus is in no dialog. */
const activeDialogTitle = (page: Page) =>
  page.evaluate(() => {
    const dialog = document.activeElement?.closest('[role="dialog"]');
    const id = dialog?.getAttribute("aria-labelledby");
    return (id && document.getElementById(id)?.textContent) || "";
  });
/** True while a node of the page is under an inert ancestor. */
const isInert = (page: Page, selector: string) =>
  page.evaluate((s) => !!document.querySelector(s)?.closest("[inert]"), selector);

const AS_FOUND = {
  "pre-hidden": { inert: false, ariaHidden: "true" },
  "pre-false": { inert: false, ariaHidden: "false" },
  "pre-inert": { inert: true, ariaHidden: null },
  plain: { inert: false, ariaHidden: null },
};

test.describe("modal page lock", () => {
  test("while open, the page is inert and hidden; elements that were already inert are left alone", async ({
    page,
  }) => {
    await open(page, LAB);
    expect(await siblings(page)).toEqual(AS_FOUND);
    await page.locator("#open-a").click();
    await expect(page.getByRole("dialog", { name: "Modal A" })).toBeVisible();
    expect(await siblings(page)).toEqual({
      "pre-hidden": { inert: true, ariaHidden: "true" },
      "pre-false": { inert: true, ariaHidden: "true" },
      // Already inert: skipped, so it keeps no aria-hidden of ours and is not ours to undo.
      "pre-inert": { inert: true, ariaHidden: null },
      plain: { inert: true, ariaHidden: "true" },
    });
  });

  test("on close, every sibling is back as it was: pre-existing aria-hidden values and inert", async ({ page }) => {
    await open(page, LAB);
    await page.locator("#open-a").click();
    await expect(page.getByRole("dialog")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog")).toHaveCount(0);
    const after = await siblings(page);
    expect(after.plain, "plain: inert off, aria-hidden removed").toEqual(AS_FOUND.plain);
    expect(after["pre-hidden"], "pre-hidden keeps its own aria-hidden=true").toEqual(AS_FOUND["pre-hidden"]);
    expect(after["pre-false"], "pre-false gets its aria-hidden=false back, not removed").toEqual(
      AS_FOUND["pre-false"],
    );
    expect(after["pre-inert"], "pre-inert stays inert").toEqual(AS_FOUND["pre-inert"]);
  });

  test("body scroll is locked while open and goes back to what it was, even if that was set", async ({ page }) => {
    await open(page, LAB);
    await page.evaluate(() => {
      document.body.style.overflow = "scroll";
    });
    await page.locator("#open-a").click();
    await expect(page.getByRole("dialog")).toBeVisible();
    expect(await overflow(page)).toBe("hidden");
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog")).toHaveCount(0);
    expect(await overflow(page)).toBe("scroll");
  });

  test("unmounting a modal while it is open cleans up inert, aria-hidden, scroll lock and the key listener", async ({
    page,
  }) => {
    await open(page, LAB);
    // Count the keydown listeners that are added to the document and not yet removed.
    await page.evaluate(() => {
      const live = new Set<unknown>();
      const add = document.addEventListener.bind(document);
      const remove = document.removeEventListener.bind(document);
      document.addEventListener = ((type: string, fn: never, o?: never) => {
        if (type === "keydown") live.add(fn);
        return add(type, fn, o);
      }) as typeof document.addEventListener;
      document.removeEventListener = ((type: string, fn: never, o?: never) => {
        if (type === "keydown") live.delete(fn);
        return remove(type, fn, o);
      }) as typeof document.removeEventListener;
      (window as unknown as { __keydownLive: Set<unknown> }).__keydownLive = live;
    });
    const listeners = () =>
      page.evaluate(() => (window as unknown as { __keydownLive: Set<unknown> }).__keydownLive.size);
    const before = await listeners();
    await page.evaluate(() => {
      document.body.style.overflow = "scroll";
    });
    await page.locator("#open-a").click();
    await expect(page.getByRole("dialog")).toBeVisible();
    expect(await listeners(), "a listener is added while open").toBe(before + 1);

    await lab(page, "setMounted", false);
    await expect(page.getByRole("dialog")).toHaveCount(0);
    expect(await siblings(page)).toEqual(AS_FOUND);
    expect(await overflow(page)).toBe("scroll");
    expect(await isInert(page, "#open-a"), "the story page is usable again").toBe(false);
    expect(await listeners(), "the listener is gone").toBe(before);
    // And Escape now does nothing: no modal is left to close.
    await page.keyboard.press("Escape");
    expect(await labCloses(page)).toEqual({ a: 0, b: 0 });
  });
});

test.describe("modal stack", () => {
  async function openBoth(page: Page) {
    await open(page, LAB);
    await page.locator("#open-a").click();
    await expect(page.getByRole("dialog", { name: "Modal A" })).toBeVisible();
    await page.locator("#open-b").click();
    await expect(page.getByRole("dialog", { name: "Modal B" })).toBeVisible();
  }

  test("only the top modal is live: A is inert under B, and Tab stays inside B", async ({ page }) => {
    await openBoth(page);
    expect(await isInert(page, '[aria-label="A field"]')).toBe(true);
    expect(await isInert(page, '[aria-label="B field"]')).toBe(false);
    expect(await activeId(page)).toBe("b-field");
    for (let i = 0; i < 6; i++) {
      await page.keyboard.press("Tab");
      expect(await activeDialogTitle(page), `Tab ${i + 1}`).toBe("Modal B");
    }
  });

  test("one Escape closes only the top modal; the next closes the one under it", async ({ page }) => {
    await openBoth(page);
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog", { name: "Modal B" })).toHaveCount(0);
    await expect(page.getByRole("dialog", { name: "Modal A" })).toBeVisible();
    expect(await labCloses(page)).toEqual({ a: 0, b: 1 });
    // A is the top again: it takes part in the page, focus is back on the control that opened B, the page is still locked.
    expect(await isInert(page, '[aria-label="A field"]')).toBe(false);
    expect(await activeId(page)).toBe("open-b");
    expect((await siblings(page)).plain.inert).toBe(true);
    expect(await overflow(page)).toBe("hidden");

    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog")).toHaveCount(0);
    expect(await labCloses(page)).toEqual({ a: 1, b: 1 });
    expect(await siblings(page)).toEqual(AS_FOUND);
    expect(await overflow(page)).toBe("");
    expect(await activeId(page)).toBe("open-a");
  });

  test("closing the lower modal first keeps the page locked until the top one is gone", async ({ page }) => {
    await openBoth(page);
    await lab(page, "setA", false);
    await expect(page.getByRole("dialog", { name: "Modal A" })).toHaveCount(0);
    await expect(page.getByRole("dialog", { name: "Modal B" })).toBeVisible();
    // B is still on top and nothing of the page came back to life.
    expect((await siblings(page)).plain).toEqual({ inert: true, ariaHidden: "true" });
    expect(await overflow(page)).toBe("hidden");
    expect(await isInert(page, "#open-a")).toBe(true);
    expect(await isInert(page, '[aria-label="B field"]')).toBe(false);
    expect(await insideDialog(page), "focus was not taken from B").toBe(true);

    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog")).toHaveCount(0);
    expect(await siblings(page)).toEqual(AS_FOUND);
    expect(await overflow(page)).toBe("");
    expect(await isInert(page, "#open-a")).toBe(false);
  });
});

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

  test("the more link calls more.onClick", async ({ page }) => {
    await open(page, "surfaces-lane");
    const more = page.getByRole("link", { name: "29 more" });
    const clicks = () =>
      page.evaluate(() => (window as unknown as { __ssLane?: { more: number } }).__ssLane?.more ?? 0);
    expect(await clicks()).toBe(0);
    await more.click();
    expect(await clicks()).toBe(1);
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
