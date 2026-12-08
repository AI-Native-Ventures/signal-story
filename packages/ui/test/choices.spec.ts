import { type Page, expect, test } from "@playwright/test";
import { allStories, blockRemote, viewports } from "./helpers.ts";

// Choice controls: keyboard and pointer behaviour. The pixel checks are in visual.spec.ts (stories "choices-*").

async function open(page: Page, id: string) {
  const blocked = await blockRemote(page);
  await page.goto(`/#${id}`);
  await page.locator("[data-story]").waitFor();
  await page.evaluate(() => document.fonts.ready);
  return blocked;
}

const calls = (page: Page) => page.evaluate(() => (window as unknown as { __ssCalls?: string[] }).__ssCalls ?? []);

test.describe("choices toggles", () => {
  test.use({ viewport: viewports.phone, deviceScaleFactor: 1 });

  // [story, role, accessible name, state attribute]
  const toggles: Array<[string, "switch" | "checkbox" | "button", string, "aria-checked" | "aria-pressed"]> = [
    ["choices-live-switch-phone", "switch", "Live switch", "aria-checked"],
    ["choices-live-checkbox", "checkbox", "Live checkbox", "aria-checked"],
    ["choices-live-choice-card", "button", "Live card Pick me", "aria-pressed"],
    ["choices-live-choice-pill", "button", "Live pill", "aria-pressed"],
    ["choices-live-day-tile", "button", "Wed 9", "aria-pressed"],
  ];

  for (const [id, role, name, attr] of toggles) {
    test(`Space and Enter toggle: ${id}`, async ({ page }) => {
      const blocked = await open(page, id);
      const control = page.getByRole(role, { name });
      await expect(control).toHaveAttribute(attr, "false");
      await control.focus();
      await page.keyboard.press("Space");
      await expect(control).toHaveAttribute(attr, "true");
      await page.keyboard.press("Space");
      await expect(control).toHaveAttribute(attr, "false");
      await page.keyboard.press("Enter");
      await expect(control).toHaveAttribute(attr, "true");
      await control.click();
      await expect(control).toHaveAttribute(attr, "false");
      expect(blocked).toEqual([]);
    });
  }

  test("Space toggles the admin switch and filter chip", async ({ page }) => {
    await page.setViewportSize(viewports.admin);
    await open(page, "choices-live-switch-admin");
    const sw = page.getByRole("switch", { name: "Live switch" });
    await sw.focus();
    await page.keyboard.press("Space");
    await expect(sw).toHaveAttribute("aria-checked", "true");
    await open(page, "choices-live-filter-chip");
    const chip = page.getByRole("button", { name: "Live chip 3" });
    await chip.focus();
    await page.keyboard.press("Space");
    await expect(chip).toHaveAttribute("aria-pressed", "true");
  });

  test("a radio is picked by Space and never un-picks itself", async ({ page }) => {
    await open(page, "choices-live-radios");
    const a = page.getByRole("radio", { name: "Radio a" });
    const b = page.getByRole("radio", { name: "Radio b" });
    await expect(a).toHaveAttribute("aria-checked", "true");
    await b.focus();
    await page.keyboard.press("Space");
    await expect(b).toHaveAttribute("aria-checked", "true");
    await expect(a).toHaveAttribute("aria-checked", "false");
    await page.keyboard.press("Space");
    await expect(b).toHaveAttribute("aria-checked", "true");
  });

  test("the dropdown trigger reports open and ignores clicks while loading", async ({ page }) => {
    await page.setViewportSize(viewports.admin);
    await open(page, "choices-live-dropdown");
    const trigger = page.getByRole("button", { name: "Live menu" });
    await expect(trigger).toHaveAttribute("aria-haspopup", "listbox");
    await expect(trigger).toHaveAttribute("aria-expanded", "false");
    await trigger.focus();
    await page.keyboard.press("Space");
    await expect(trigger).toHaveAttribute("aria-expanded", "true");

    await open(page, "choices-dropdown-trigger-admin-default");
    await page.getByRole("button", { name: "Today" }).click();
    expect(await calls(page)).toEqual(["choices-dropdown-trigger-admin-default"]);

    await open(page, "choices-dropdown-trigger-admin-loading");
    const loading = page.getByRole("button", { name: "Today" });
    await expect(loading).toHaveAttribute("aria-busy", "true");
    await loading.click();
    expect(await calls(page)).toEqual([]);
  });
});

test.describe("choices segmented", () => {
  for (const surface of ["admin", "phone"] as const) {
    test.describe(surface, () => {
      test.use({ viewport: viewports[surface], deviceScaleFactor: 1 });
      const id = `choices-live-segmented-${surface}`;
      const option = (page: Page, name: string) => page.getByRole("radio", { name });

      test(`arrow keys move and pick, skipping a disabled option: ${surface}`, async ({ page }) => {
        await open(page, id);
        await expect(page.getByRole("radiogroup", { name: "Live segmented" })).toBeVisible();
        await expect(option(page, "One")).toHaveAttribute("aria-checked", "true");
        // Tab enters the group once, on the picked option.
        await page.keyboard.press("Tab");
        await expect(option(page, "One")).toBeFocused();
        await page.keyboard.press("ArrowRight");
        await expect(option(page, "Three")).toBeFocused();
        await expect(option(page, "Three")).toHaveAttribute("aria-checked", "true");
        await expect(option(page, "One")).toHaveAttribute("aria-checked", "false");
        await page.keyboard.press("ArrowDown");
        await expect(option(page, "Four")).toHaveAttribute("aria-checked", "true");
        await page.keyboard.press("ArrowRight");
        await expect(option(page, "One")).toBeFocused();
        await expect(option(page, "One")).toHaveAttribute("aria-checked", "true");
        await page.keyboard.press("ArrowLeft");
        await expect(option(page, "Four")).toHaveAttribute("aria-checked", "true");
        await page.keyboard.press("Home");
        await expect(option(page, "One")).toHaveAttribute("aria-checked", "true");
        await page.keyboard.press("End");
        await expect(option(page, "Four")).toHaveAttribute("aria-checked", "true");
        // The disabled option is never picked, by key or by click.
        await option(page, "Two").click({ force: true });
        await expect(option(page, "Two")).toHaveAttribute("aria-checked", "false");
        await expect(option(page, "Four")).toHaveAttribute("aria-checked", "true");
      });

      test(`one tab stop, and a click picks: ${surface}`, async ({ page }) => {
        await open(page, id);
        const stops = await page.locator('[role="radio"][tabindex="0"]').count();
        expect(stops).toBe(1);
        await option(page, "Three").click();
        await expect(option(page, "Three")).toHaveAttribute("aria-checked", "true");
        await expect(page.locator('[role="radio"][tabindex="0"]')).toHaveText("Three");
        // Shift+Arrow is not a movement key.
        await option(page, "Three").focus();
        await page.keyboard.press("Shift+ArrowRight");
        await expect(option(page, "Three")).toHaveAttribute("aria-checked", "true");
      });
    });
  }
});

// Every story that shows a disabled control: clicking it and pressing Space does nothing.
const disabledStories = (await allStories()).filter((s) => s.disabled && s.id.startsWith("choices-"));

for (const surface of ["admin", "phone"] as const) {
  test.describe(`choices disabled ${surface}`, () => {
    test.use({ viewport: viewports[surface], deviceScaleFactor: 1 });

    for (const story of disabledStories.filter((s) => s.surface === surface)) {
      test(`disabled does not toggle or fire: ${story.id}`, async ({ page }) => {
        const blocked = await open(page, story.id);
        const controls = page.locator('[data-story] [aria-disabled="true"]');
        const count = await controls.count();
        expect(count, "a disabled story must contain a disabled control").toBeGreaterThan(0);
        const state = () =>
          page.locator("[data-story] [aria-checked], [data-story] [aria-pressed]").evaluateAll((els) =>
            els.map((e) => `${e.getAttribute("aria-checked")}/${e.getAttribute("aria-pressed")}`),
          );
        const before = await state();
        for (let i = 0; i < count; i++) {
          const control = controls.nth(i);
          // Playwright waits forever for an aria-disabled element to become "enabled": force the click through.
          await control.click({ force: true });
          await control.focus();
          await page.keyboard.press("Space");
          await page.keyboard.press("Enter");
          await page.keyboard.press("ArrowRight");
        }
        expect(await calls(page)).toEqual([]);
        expect(await state()).toEqual(before);
        expect(blocked).toEqual([]);
      });
    }
  });
}

test.describe("choices disabled looks", () => {
  test.use({ viewport: viewports.admin, deviceScaleFactor: 1 });

  test("disabled switch drawn on: knob at the right, ring and outline #8A8A94", async ({ page }) => {
    await open(page, "choices-switch-admin-disabled-on");
    const sw = page.getByRole("switch", { name: "On or off" });
    await expect(sw).toHaveAttribute("aria-checked", "true");
    await expect(sw).toHaveAttribute("aria-disabled", "true");
    const look = await sw.evaluate((el) => {
      const knob = el.firstElementChild as HTMLElement;
      const track = el.getBoundingClientRect();
      const k = knob.getBoundingClientRect();
      return {
        knobCentre: k.x + k.width / 2 - track.x,
        trackWidth: track.width,
        trackFill: getComputedStyle(el).backgroundColor,
        trackOutline: getComputedStyle(el).boxShadow,
        knobFill: getComputedStyle(knob).backgroundColor,
        knobRing: getComputedStyle(knob).boxShadow,
      };
    });
    expect(look.knobCentre).toBeGreaterThan(look.trackWidth / 2);
    expect(look.trackFill).toBe("rgb(244, 244, 246)");
    expect(look.trackOutline).toContain("rgb(138, 138, 148)");
    expect(look.knobFill).toBe("rgb(255, 255, 255)");
    expect(look.knobRing).toContain("rgb(138, 138, 148)");
  });

  test("disabled segmented control mutes the picked option too", async ({ page }) => {
    await open(page, "choices-segmented-admin-disabled");
    const picked = page.getByRole("radio", { checked: true });
    await expect(picked).toHaveAttribute("aria-disabled", "true");
    await expect(picked).toHaveCSS("background-color", "rgb(226, 226, 231)");
    await expect(picked).toHaveCSS("color", "rgb(106, 106, 117)");
  });

  test("disabled checkbox outline is #8A8A94", async ({ page }) => {
    await open(page, "choices-checkbox-admin-disabled");
    const box = page.getByRole("checkbox", { name: "Select" });
    await expect(box).toHaveCSS("border-top-color", "rgb(138, 138, 148)");
    await expect(box).toHaveCSS("background-color", "rgb(244, 244, 246)");
  });
});

const errorStories = (await allStories()).filter((s) => s.id.startsWith("choices-") && s.id.endsWith("-error"));

test.describe("choices error", () => {
  test.use({ viewport: viewports.phone, deviceScaleFactor: 1 });

  for (const story of errorStories) {
    test(`error sets aria-invalid and links its message: ${story.id}`, async ({ page }) => {
      await page.setViewportSize(viewports[story.surface]);
      await open(page, story.id);
      const control = page.locator("[data-story] [aria-invalid='true']");
      await expect(control).toHaveCount(1);
      const described = await control.getAttribute("aria-describedby");
      expect(described).toBeTruthy();
      const message = page.locator(`[id="${described}"]`);
      await expect(message).toHaveCount(1);
      await expect(message).not.toBeEmpty();
      await expect(message).toHaveCSS("color", "rgb(142, 27, 27)");
    });
  }
});
