import { type Locator, type Page, expect, test } from "@playwright/test";
import { allStories, blockRemote, familySelected, viewports } from "./helpers.ts";

// A run narrowed to other story files (SS_STORY_FILES) has nothing to say about this family.
test.skip(!(await familySelected("choices.stories.tsx")), "choices.stories.tsx is not in this run");

// Choice controls: keyboard and pointer behaviour. The pixel checks are in visual.spec.ts (stories "choices-*").

async function open(page: Page, id: string) {
  const blocked = await blockRemote(page);
  await page.goto(`/#${id}`);
  await page.locator("[data-story]").waitFor();
  await page.evaluate(() => document.fonts.ready);
  return blocked;
}

const calls = (page: Page) => page.evaluate(() => (window as unknown as { __ssCalls?: string[] }).__ssCalls ?? []);

test.describe("choices read-only switch", () => {
  test.use({ viewport: viewports.admin, deviceScaleFactor: 1 });

  test("a read-only switch is announced as read only and a click or Space changes nothing", async ({ page }) => {
    await open(page, "choices-live-switch-readonly");
    const toggle = page.getByRole("switch", { name: "Read only switch" });
    await expect(toggle).toHaveAttribute("aria-readonly", "true");
    await expect(toggle).toHaveAttribute("aria-checked", "true");
    await toggle.click();
    await toggle.focus();
    await page.keyboard.press("Space");
    await expect(toggle).toHaveAttribute("aria-checked", "true");
    await expect(page.getByLabel("Changes")).toHaveText("0");
  });
});

test.describe("choices toggles", () => {
  test.use({ viewport: viewports.phone, deviceScaleFactor: 1 });

  // [story, role, accessible name, state attribute]
  const toggles: Array<[string, "switch" | "checkbox" | "button", string, "aria-checked" | "aria-pressed"]> = [
    ["choices-live-switch-phone", "switch", "Live switch", "aria-checked"],
    ["choices-live-checkbox", "checkbox", "Live checkbox", "aria-checked"],
    ["choices-live-choice-card", "button", "Live card Pick me", "aria-pressed"],
    ["choices-live-agent-chip", "button", "Live agent", "aria-pressed"],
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

test.describe("choices action pill", () => {
  test.use({ viewport: viewports.admin, deviceScaleFactor: 1 });

  test("a plain button: click, Space and Enter press it, and it never shows a pressed state", async ({ page }) => {
    const blocked = await open(page, "choices-live-choice-pill-action");
    const pill = page.getByRole("button", { name: "Live action" });
    await expect(pill).not.toHaveAttribute("aria-pressed", /.*/);
    await pill.click();
    await pill.focus();
    await page.keyboard.press("Space");
    await page.keyboard.press("Enter");
    expect(await calls(page)).toEqual([
      "choices-live-choice-pill-action",
      "choices-live-choice-pill-action",
      "choices-live-choice-pill-action",
    ]);
    await expect(pill).not.toHaveAttribute("aria-pressed", /.*/);
    expect(blocked).toEqual([]);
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

// A selected control keeps its selected look under the pointer and while pressed (review I1).
const lookOf = (control: Locator) =>
  control.evaluate((el) => {
    const s = getComputedStyle(el);
    return {
      background: s.backgroundColor,
      color: s.color,
      borderColor: s.borderTopColor,
      borderWidth: s.borderTopWidth,
    };
  });

type SelectedCase = {
  story: string;
  surface: "admin" | "phone";
  role: "button" | "radio" | "switch" | "checkbox";
  name: string;
  /** The look changes on hover when the control is not selected (a sanity check that hover rules still apply). */
  hoverChangesIdle: boolean;
};

const selectedCases: SelectedCase[] = [
  { story: "choices-live-filter-chip", surface: "admin", role: "button", name: "Live chip 3", hoverChangesIdle: true },
  { story: "choices-live-agent-chip", surface: "admin", role: "button", name: "Live agent", hoverChangesIdle: true },
  { story: "choices-live-choice-pill-admin", surface: "admin", role: "button", name: "Live pill", hoverChangesIdle: true },
  { story: "choices-live-choice-pill", surface: "phone", role: "button", name: "Live pill", hoverChangesIdle: true },
  { story: "choices-live-day-tile", surface: "phone", role: "button", name: "Wed 9", hoverChangesIdle: true },
  { story: "choices-live-choice-card", surface: "phone", role: "button", name: "Live card Pick me", hoverChangesIdle: true },
  { story: "choices-live-segmented-admin", surface: "admin", role: "radio", name: "Three", hoverChangesIdle: true },
  { story: "choices-live-segmented-phone", surface: "phone", role: "radio", name: "Three", hoverChangesIdle: true },
  { story: "choices-live-switch-admin", surface: "admin", role: "switch", name: "Live switch", hoverChangesIdle: false },
  { story: "choices-live-switch-phone", surface: "phone", role: "switch", name: "Live switch", hoverChangesIdle: false },
  { story: "choices-live-checkbox", surface: "phone", role: "checkbox", name: "Live checkbox", hoverChangesIdle: false },
];

test.describe("choices selected look under hover and press", () => {
  test.use({ deviceScaleFactor: 1 });

  for (const c of selectedCases) {
    test(`selected look holds on hover and press: ${c.story}`, async ({ page }) => {
      await page.setViewportSize(viewports[c.surface]);
      await open(page, c.story);
      const control = page.getByRole(c.role, { name: c.name });
      // The pointer starts elsewhere, so the idle looks are measured un-hovered.
      await page.mouse.move(1, 1);
      const idle = await lookOf(control);
      if (c.hoverChangesIdle) {
        await control.hover();
        expect(await lookOf(control), "hover must still change an unselected control").not.toEqual(idle);
        await page.mouse.move(1, 1);
      }
      await control.click();
      await page.mouse.move(1, 1);
      const selected = await lookOf(control);
      await control.hover();
      expect(await lookOf(control), "hovered").toEqual(selected);
      await page.mouse.down();
      expect(await lookOf(control), "pressed").toEqual(selected);
      // Release away from the control so the press is not a second click.
      await page.mouse.move(1, 1);
      await page.mouse.up();
      expect(await lookOf(control), "released").toEqual(selected);
    });
  }

  test("a loading dropdown trigger ignores hover and press", async ({ page }) => {
    await page.setViewportSize(viewports.admin);
    await open(page, "choices-dropdown-trigger-admin-loading");
    const trigger = page.getByRole("button", { name: "Today" });
    await page.mouse.move(1, 1);
    const idle = await lookOf(trigger);
    await trigger.hover();
    expect(await lookOf(trigger), "hovered").toEqual(idle);
    await page.mouse.down();
    expect(await lookOf(trigger), "pressed").toEqual(idle);
    await page.mouse.move(1, 1);
    await page.mouse.up();
  });

  test("a disabled filter chip ignores hover and press", async ({ page }) => {
    await page.setViewportSize(viewports.admin);
    await open(page, "choices-filter-chip-admin-disabled");
    const chip = page.locator('[data-story] [aria-disabled="true"]');
    await page.mouse.move(1, 1);
    const idle = await lookOf(chip);
    await chip.hover({ force: true });
    expect(await lookOf(chip), "hovered").toEqual(idle);
    await page.mouse.down();
    expect(await lookOf(chip), "pressed").toEqual(idle);
    await page.mouse.move(1, 1);
    await page.mouse.up();
  });
});

// Visible labels (review I2): one owner per label, and the label text is part of the click target.
test.describe("choices labels", () => {
  test.use({ viewport: viewports.phone, deviceScaleFactor: 1 });

  test("clicking a visible label toggles the control, and the name has one owner", async ({ page }) => {
    await open(page, "choices-live-labelled");
    const sw = page.getByRole("switch", { name: "Reminders" });
    await expect(sw).toHaveCount(1);
    await expect(sw).toHaveAttribute("aria-checked", "false");
    // The name comes from the real <label for>, not from a second attribute.
    await expect(sw).not.toHaveAttribute("aria-label", /.*/);
    await expect(sw).not.toHaveAttribute("aria-labelledby", /.*/);
    const id = await sw.getAttribute("id");
    expect(id).toBeTruthy();
    await expect(page.locator(`label[for="${id}"]`)).toHaveText("Reminders");
    await expect(page.getByLabel("Reminders")).toHaveCount(1);
    await page.locator("label", { hasText: "Reminders" }).click();
    await expect(sw).toHaveAttribute("aria-checked", "true");
    // Announced once: one switch with that name in the accessibility tree.
    const tree = await page.locator("[data-story]").ariaSnapshot();
    expect(tree.match(/switch "Reminders"/g)).toHaveLength(1);
    expect(tree).not.toContain('"Reminders Reminders"');
  });

  test("a checkbox forwards its id and a click on its label ticks it", async ({ page }) => {
    await open(page, "choices-live-labelled");
    const box = page.getByRole("checkbox", { name: "I agree" });
    await expect(box).toHaveAttribute("id", "agree-box");
    await expect(box).toHaveAttribute("aria-checked", "false");
    await page.locator('label[for="agree-box"]').click();
    await expect(box).toHaveAttribute("aria-checked", "true");
    // The keyboard still works on the control itself.
    await box.focus();
    await page.keyboard.press("Space");
    await expect(box).toHaveAttribute("aria-checked", "false");
  });

  test("labelledBy points at the screen's own text and adds no aria-label", async ({ page }) => {
    await open(page, "choices-live-labelled");
    const sw = page.getByRole("switch", { name: "Weekly digest" });
    await expect(sw).toHaveAttribute("aria-labelledby", "digest-text");
    await expect(sw).not.toHaveAttribute("aria-label", /.*/);
    await expect(page.getByLabel("Weekly digest")).toHaveCount(1);
    await sw.click();
    await expect(sw).toHaveAttribute("aria-checked", "true");
  });

  test("clicking the label of a disabled control does nothing", async ({ page }) => {
    await open(page, "choices-live-labelled");
    const sw = page.getByRole("switch", { name: "Locked" });
    await expect(sw).toHaveAttribute("aria-disabled", "true");
    // Playwright treats a label of an aria-disabled control as not enabled: force the click through.
    await page.locator("label", { hasText: "Locked" }).click({ force: true });
    await expect(sw).toHaveAttribute("aria-checked", "false");
  });

  test("clicking a radio's label picks it and never un-picks it", async ({ page }) => {
    await open(page, "choices-live-labelled");
    const email = page.getByRole("radio", { name: "Email" });
    const sms = page.getByRole("radio", { name: "SMS" });
    await expect(email).toHaveAttribute("aria-checked", "true");
    await page.locator("label", { hasText: "SMS" }).click();
    await expect(sms).toHaveAttribute("aria-checked", "true");
    await expect(email).toHaveAttribute("aria-checked", "false");
    await page.locator("label", { hasText: "SMS" }).click();
    await expect(sms).toHaveAttribute("aria-checked", "true");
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
