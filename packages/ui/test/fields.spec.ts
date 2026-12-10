import { type Page, expect, test } from "@playwright/test";
import { blockRemote, everyStory, familySelected, viewports } from "./helpers.ts";

// A run narrowed to other story files (SS_STORY_FILES) has nothing to say about this family.
test.skip(!(await familySelected("fields.stories.tsx", "fields-states.stories.tsx")), "fields.stories.tsx is not in this run");

// Interaction tests for the fields family. They open the gallery stories (see gallery/stories/fields*.stories.tsx).

const RING = { style: "solid", width: "3px", offset: "3px", color: "rgb(194, 80, 10)" };

async function open(page: Page, id: string) {
  const blocked = await blockRemote(page);
  await page.goto(`/#${id}`);
  await page.locator("[data-story]").waitFor();
  await page.evaluate(() => document.fonts.ready);
  return blocked;
}

const activeLabel = (page: Page) => page.evaluate(() => document.activeElement?.getAttribute("aria-label") ?? null);

const storiesWith = async (pick: (id: string, s: { ref?: unknown; disabled?: boolean }) => boolean) =>
  (await everyStory()).filter((s) => pick(s.id, s));

test.describe("fields admin", () => {
  test.use({ viewport: viewports.admin, deviceScaleFactor: 1 });

  test("error sets aria-invalid and links the message with aria-describedby, and clears when fixed", async ({ page }) => {
    await open(page, "fields-live-text");
    const input = page.getByLabel("Name");
    await expect(input).toHaveAttribute("aria-invalid", "true");
    const describedBy = await input.getAttribute("aria-describedby");
    expect(describedBy).toBeTruthy();
    await expect(page.locator(`[id="${describedBy}"]`)).toHaveText("Add your name");
    await input.fill("Ada");
    await expect(input).not.toHaveAttribute("aria-invalid", "true");
    await expect(input).not.toHaveAttribute("aria-describedby", /.+/);
    await expect(page.locator(".ss-field-message")).toHaveCount(0);
    await expect(page.getByTestId("out")).toHaveText("Ada");
  });

  test("every approved error state sets aria-invalid and points at its message", async ({ page }) => {
    // Opens many stories one after another. About 10 s on an Apple Silicon Mac, but a whole shard is about 4 times
    // slower on the x64 Mac runner (macos-15-intel: 10.7 min against 2.6 min on arm64 for the same 321 tests), where
    // this test hit the default 30 s limit in two CI runs. test.slow() triples it to 90 s, for this test only.
    test.slow();
    // fields-otp-error is the red row without its message (the board crop is the row only); the message
    // link for code entry is checked on fields-live-otp-error below.
    const errorStories = await storiesWith(
      (id, s) => id.startsWith("fields-") && /-error(-entrepreneur)?$/.test(id) && !!s.ref && id !== "fields-otp-error",
    );
    expect(errorStories.length).toBeGreaterThanOrEqual(9);
    for (const story of errorStories) {
      await open(page, story.id);
      const control = page.locator('[data-story] [aria-invalid="true"]').first();
      await expect(control, story.id).toBeVisible();
      const id = await control.getAttribute("aria-describedby");
      expect(id, story.id).toBeTruthy();
      await expect(page.locator(`[id="${id}"]`), story.id).not.toHaveText("");
    }
  });

  test("number field flags text that is not digits", async ({ page }) => {
    await open(page, "fields-live-number");
    const input = page.getByLabel("Value");
    await expect(input).not.toHaveAttribute("aria-invalid", "true");
    await input.fill("12a");
    await expect(input).toHaveAttribute("aria-invalid", "true");
    await expect(page.locator(".ss-field-message")).toHaveText("Use numbers only");
  });

  test("number field commits on Enter and on blur, never while typing", async ({ page }) => {
    await open(page, "fields-live-number");
    const input = page.getByLabel("Value");
    const committed = page.getByTestId("committed");
    await input.fill("9");
    await input.pressSequentially("0");
    await expect(committed).toHaveText("");
    await input.press("Enter");
    await expect(committed).toHaveText("90");
    await input.fill("7");
    await input.blur();
    await expect(committed).toHaveText("90,7");
  });

  test("number field: Escape asks for the starting text back and commits nothing", async ({ page }) => {
    await open(page, "fields-live-number");
    const input = page.getByLabel("Value");
    await input.fill("12");
    await input.press("Escape");
    await expect(input).toHaveValue("100");
    await expect(page.getByTestId("committed")).toHaveText("");
  });

  test("search trailingLive: the count is a status that stays in the page while empty and takes no room", async ({ page }) => {
    await open(page, "fields-admin-search-page");
    await expect(page.getByRole("status")).toHaveText("4 results");
    await open(page, "fields-admin-search-page-live-empty");
    const status = page.getByRole("status");
    await expect(status).toHaveCount(1);
    await expect(status).toHaveText("");
    const box = await status.boundingBox();
    expect(box?.width ?? 0).toBe(0);
  });

  test("number field readOnly shows its value and takes no typing", async ({ page }) => {
    await open(page, "fields-admin-number-readonly");
    const input = page.getByLabel("Value");
    await expect(input).toHaveAttribute("readonly", "");
    await input.click();
    await page.keyboard.type("9");
    await expect(input).toHaveValue("72");
  });

  test("text area and search take typing", async ({ page }) => {
    await open(page, "fields-live-textarea");
    await page.getByLabel("Reply").fill("hello");
    await expect(page.getByLabel("Reply")).toHaveValue("hello");
    await open(page, "fields-live-search");
    await page.getByLabel("Search clients").fill("kasi");
    await expect(page.getByLabel("Search clients")).toHaveValue("kasi");
  });

  test("every field's placeholder is #6A6A75, and the larger search sizes have no input padding", async ({ page }) => {
    // Opens many stories one after another. About 10 s on an Apple Silicon Mac, but a whole shard is about 4 times
    // slower on the x64 Mac runner (macos-15-intel: 10.7 min against 2.6 min on arm64 for the same 321 tests), where
    // this test hit the default 30 s limit in two CI runs. test.slow() triples it to 90 s, for this test only.
    test.slow();
    const placeholderColor = (selector: string) =>
      page.locator(selector).first().evaluate((el) => {
        const s = getComputedStyle(el, "::placeholder");
        return { color: s.color, fill: s.webkitTextFillColor, opacity: s.opacity };
      });
    const grey = { color: "rgb(106, 106, 117)", fill: "rgb(106, 106, 117)", opacity: "1" };
    for (const [id, selector, surface] of [
      ["fields-admin-text-placeholder", "input", "admin"],
      ["fields-admin-textarea-labelled", "textarea", "admin"],
      ["fields-admin-search-fill", "input", "admin"],
      ["fields-admin-search-industry", "input", "admin"],
      ["fields-admin-search-leads", "input", "admin"],
      ["fields-phone-text-placeholder", "input", "phone"],
      ["fields-phone-textarea", "textarea", "phone"],
      ["fields-chat-client", "input", "phone"],
    ] as const) {
      await page.setViewportSize(viewports[surface]);
      await open(page, id);
      expect(await placeholderColor(`[data-story] ${selector}`), id).toEqual(grey);
    }
    await page.setViewportSize(viewports.admin);
    for (const id of ["fields-admin-search-industry", "fields-admin-search-main", "fields-admin-search-leads", "fields-admin-search-page"]) {
      await open(page, id);
      const padding = await page.locator("[data-story] input").evaluate((el) => {
        const s = getComputedStyle(el);
        return [s.paddingLeft, s.paddingRight];
      });
      expect(padding, id).toEqual(["0px", "0px"]);
    }
  });

  test("the focus ring shows on every field, also where the board sets outline 0 on the input", async ({ page }) => {
    for (const [id, selector] of [
      ["fields-live-text", "input"],
      ["fields-live-number", "input"],
      ["fields-live-textarea", "textarea"],
      // The search input has outline 0 on the boards: the ring is drawn on the box around it.
      ["fields-live-search", "label.ss-search-field"],
    ] as const) {
      await open(page, id);
      await page.keyboard.press("Tab");
      const ring = await page.locator(selector).first().evaluate((el) => {
        const s = getComputedStyle(el);
        return { style: s.outlineStyle, width: s.outlineWidth, offset: s.outlineOffset, color: s.outlineColor };
      });
      expect(ring, id).toEqual(RING);
    }
    await open(page, "fields-live-search");
    await page.keyboard.press("Tab");
    expect(await page.locator("input").evaluate((el) => getComputedStyle(el).outlineStyle)).toBe("none");
  });
});

test.describe("fields phone", () => {
  test.use({ viewport: viewports.phone, deviceScaleFactor: 1 });

  test("phone field and sign-in field take typing and show the ring on Tab", async ({ page }) => {
    for (const [id, label] of [
      ["fields-live-phone", "Business name"],
      ["fields-live-signin", "Your WhatsApp number"],
    ] as const) {
      await open(page, id);
      await page.keyboard.press("Tab");
      await expect(page.getByLabel(label)).toBeFocused();
      const ring = await page.getByLabel(label).evaluate((el) => {
        const s = getComputedStyle(el);
        return { style: s.outlineStyle, width: s.outlineWidth, offset: s.outlineOffset, color: s.outlineColor };
      });
      expect(ring, id).toEqual(RING);
      await page.keyboard.type("0825550142");
      await expect(page.getByLabel(label)).toHaveValue("0825550142");
    }
  });

  test("chat input: Enter sends the text and the field empties", async ({ page }) => {
    await open(page, "fields-live-chat");
    const input = page.getByLabel("Your message");
    await input.fill("hello there");
    await input.press("Enter");
    await expect(page.getByTestId("out")).toHaveText("hello there");
    await expect(input).toHaveValue("");
  });

  test.describe("code entry", () => {
    const box = (page: Page, n: number) => page.getByLabel(`Digit ${n}`);
    const values = (page: Page) =>
      page.locator("[data-story] input").evaluateAll((els) => els.map((e) => (e as HTMLInputElement).value));
    const paste = (page: Page, n: number, text: string) =>
      box(page, n).evaluate((el, value) => {
        const data = new DataTransfer();
        data.setData("text/plain", value);
        el.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
      }, text);

    test("paste of 123456 fills all six boxes and calls onComplete with the code", async ({ page }) => {
      await open(page, "fields-live-otp");
      await expect(page.getByTestId("out")).toHaveText("");
      await paste(page, 1, "123456");
      expect(await values(page)).toEqual(["1", "2", "3", "4", "5", "6"]);
      await expect(page.getByTestId("out")).toHaveText("123456");
    });

    test("paste ignores everything that is not a digit, and a full code pasted into a later box still starts at the first", async ({
      page,
    }) => {
      await open(page, "fields-live-otp");
      await paste(page, 1, "12 34");
      expect(await values(page)).toEqual(["1", "2", "3", "4", "", ""]);
      await expect(page.getByTestId("out")).toHaveText("");
      await paste(page, 3, "9-8-7-6-5-4");
      expect(await values(page)).toEqual(["9", "8", "7", "6", "5", "4"]);
      await expect(page.getByTestId("out")).toHaveText("987654");
    });

    test("typing moves forward one box at a time and completes on the sixth digit", async ({ page }) => {
      await open(page, "fields-live-otp");
      await page.keyboard.press("Tab");
      await expect.poll(() => activeLabel(page)).toBe("Digit 1");
      await page.keyboard.type("12");
      await expect.poll(() => activeLabel(page)).toBe("Digit 3");
      await page.keyboard.type("a");
      expect(await values(page)).toEqual(["1", "2", "", "", "", ""]);
      await page.keyboard.type("3456");
      expect(await values(page)).toEqual(["1", "2", "3", "4", "5", "6"]);
      await expect(page.getByTestId("out")).toHaveText("123456");
    });

    test("Backspace on an empty box moves back and clears the box before it", async ({ page }) => {
      await open(page, "fields-live-otp");
      await page.keyboard.press("Tab");
      await page.keyboard.type("12");
      await expect.poll(() => activeLabel(page)).toBe("Digit 3");
      await page.keyboard.press("Backspace");
      await expect.poll(() => activeLabel(page)).toBe("Digit 2");
      expect(await values(page)).toEqual(["1", "", "", "", "", ""]);
      // On a filled box, Backspace clears it and stays.
      await page.keyboard.press("Backspace");
      await expect.poll(() => activeLabel(page)).toBe("Digit 1");
      expect(await values(page)).toEqual(["", "", "", "", "", ""]);
    });

    test("arrow keys move between boxes and a click past the code lands on the first empty box", async ({ page }) => {
      await open(page, "fields-live-otp");
      await paste(page, 1, "12");
      await box(page, 1).focus();
      await page.keyboard.press("ArrowRight");
      await expect.poll(() => activeLabel(page)).toBe("Digit 2");
      await page.keyboard.press("ArrowLeft");
      await expect.poll(() => activeLabel(page)).toBe("Digit 1");
      await box(page, 6).click();
      await expect.poll(() => activeLabel(page)).toBe("Digit 3");
    });

    test("Tab passes through the group: one tab stop, forward and back, with an empty and a part-filled code", async ({
      page,
    }) => {
      await open(page, "fields-live-otp");
      const next = page.getByRole("button", { name: "Continue" });
      // Only the current box is a tab stop.
      expect(await page.locator("[data-story] input").evaluateAll((els) => els.map((e) => (e as HTMLInputElement).tabIndex))).toEqual([
        0, -1, -1, -1, -1, -1,
      ]);
      await page.keyboard.press("Tab");
      await expect.poll(() => activeLabel(page)).toBe("Digit 1");
      await page.keyboard.press("Tab");
      await expect(next).toBeFocused();
      await page.keyboard.press("Shift+Tab");
      await expect.poll(() => activeLabel(page)).toBe("Digit 1");
      // Part-filled: the tab stop moves with the current box, and Tab still leaves from it.
      await page.keyboard.type("12");
      await expect.poll(() => activeLabel(page)).toBe("Digit 3");
      await page.keyboard.press("Tab");
      await expect(next).toBeFocused();
      await page.keyboard.press("Shift+Tab");
      await expect.poll(() => activeLabel(page)).toBe("Digit 3");
      // After an arrow key moves to an earlier box, Tab leaves from that box too.
      await page.keyboard.press("ArrowLeft");
      await expect.poll(() => activeLabel(page)).toBe("Digit 2");
      await page.keyboard.press("Tab");
      await expect(next).toBeFocused();
    });

    test("a confirmed code is read only: Backspace, Delete, typing and paste change nothing and call no handler", async ({
      page,
    }) => {
      await open(page, "fields-live-otp-confirmed");
      const before = await values(page);
      expect(before).toEqual(["4", "8", "2", "9", "1", "3"]);
      for (const n of [1, 3, 6]) {
        await box(page, n).focus();
        await page.keyboard.press("Backspace");
        await page.keyboard.press("Delete");
        await page.keyboard.type("7");
        await paste(page, n, "123456");
      }
      expect(await values(page)).toEqual(before);
      expect(await page.evaluate(() => window.__ssCalls ?? 0)).toBe(0);
      // No tab stop in a confirmed code: Tab goes from the page straight to the next control.
      expect(await page.locator("[data-story] input").evaluateAll((els) => els.map((e) => (e as HTMLInputElement).tabIndex))).toEqual([
        -1, -1, -1, -1, -1, -1,
      ]);
      await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
      await page.keyboard.press("Tab");
      await expect(page.getByRole("button", { name: "Continue" })).toBeFocused();
    });

    test("two codes on one screen are told apart by their group names", async ({ page }) => {
      await open(page, "fields-live-otp-two");
      await expect(page.getByRole("group", { name: "Code from WhatsApp" })).toBeVisible();
      await expect(page.getByRole("group", { name: "Code from email" })).toBeVisible();
      await expect(page.getByRole("group", { name: "Code", exact: true })).toHaveCount(0);
    });

    test("error state: every box is aria-invalid and points at the message", async ({ page }) => {
      await open(page, "fields-live-otp-error");
      const boxes = page.locator("[data-story] input");
      await expect(boxes).toHaveCount(6);
      for (let i = 0; i < 6; i++) {
        await expect(boxes.nth(i)).toHaveAttribute("aria-invalid", "true");
        const id = await boxes.nth(i).getAttribute("aria-describedby");
        await expect(page.locator(`[id="${id}"]`)).toHaveText("Check the code");
      }
    });

    test("the group is named and each box has its own name", async ({ page }) => {
      await open(page, "fields-live-otp");
      await expect(page.getByRole("group", { name: "Code" })).toBeVisible();
      for (let n = 1; n <= 6; n++) await expect(box(page, n)).toBeVisible();
    });
  });
});

test.describe("disabled fields do nothing", () => {
  test.use({ viewport: viewports.admin, deviceScaleFactor: 1 });

  test("clicking, typing and pressing Enter or Space on a disabled field fires no handler and changes nothing", async ({
    page,
  }) => {
    // Opens many stories one after another. About 10 s on an Apple Silicon Mac, but a whole shard is about 4 times
    // slower on the x64 Mac runner (macos-15-intel: 10.7 min against 2.6 min on arm64 for the same 321 tests), where
    // this test hit the default 30 s limit in two CI runs. test.slow() triples it to 90 s, for this test only.
    test.slow();
    const disabled = await storiesWith((id, s) => id.startsWith("fields-") && !!s.disabled);
    expect(disabled.length).toBeGreaterThanOrEqual(10);
    for (const story of disabled) {
      await page.setViewportSize(viewports[story.surface]);
      await open(page, story.id);
      const before = await page.locator("[data-story]").innerHTML();
      const targets = page.locator("[data-story] input, [data-story] textarea, [data-story] button");
      const count = await targets.count();
      expect(count, story.id).toBeGreaterThan(0);
      for (let i = 0; i < count; i++) {
        await targets.nth(i).click({ force: true });
        await page.keyboard.type("x1");
        await page.keyboard.press("Enter");
        await page.keyboard.press("Space");
      }
      expect(await page.evaluate(() => window.__ssCalls ?? 0), story.id).toBe(0);
      expect(await page.locator("[data-story]").innerHTML(), story.id).toBe(before);
    }
  });
});
