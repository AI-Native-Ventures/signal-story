import { type Locator, type Page, expect, test } from "@playwright/test";
import { assertSingleRoot, blockRemote, byIdFrom, everyStory, familySelected, viewports } from "./helpers.ts";

// A tap on a phone must not leave a control in its hover look. Every real `:hover` rule sits in `@media (hover: hover)`, which
// a touch screen does not match (`hover: none`). Each control below is hovered twice: with a mouse its look changes (so the
// check can fail), and in a touch context (`hasTouch` and `isMobile`, which makes the browser report `hover: none`) it does not.
// The static check that no `:hover` rule sits outside the media query anywhere in packages/ui/src is test/library-rules.test.mjs.

const selected = await familySelected("buttons.stories.tsx", "fields.stories.tsx", "fields-states.stories.tsx");
const byId = byIdFrom(await everyStory());

/** [story, selector of the control inside it]. One per `:hover` rule that sits in buttons/ and fields/. */
const CONTROLS: ReadonlyArray<readonly [string, string]> = [
  ["buttons-admin-button-primary-default", ".ss-button"],
  ["buttons-admin-icon-button-small-default", ".ss-icon-button"],
  ["buttons-phone-icon-button-plain-default", ".ss-icon-button"],
  ["buttons-phone-link-row-site-default", ".ss-row-link"],
  ["fields-admin-field-text-default", ".ss-text-field"],
  ["fields-admin-field-number-default", ".ss-number-field"],
  ["fields-admin-field-textarea-default", ".ss-text-area"],
  ["fields-admin-field-search-default", ".ss-search-field"],
  ["fields-chat-client", ".ss-chat-input"],
  ["fields-phone-signin", ".ss-phone-field"],
  ["fields-phone-field-code-digit-default", ".ss-code-digit"],
];

const look = (el: Locator) =>
  el.evaluate((node) => {
    const c = getComputedStyle(node);
    return { background: c.backgroundColor, border: `${c.borderTopWidth} ${c.borderTopColor}`, radius: c.borderTopLeftRadius };
  });

async function openAndHover(page: Page, id: string, selector: string) {
  const story = byId(id);
  await page.setViewportSize(viewports[story.surface]);
  const blocked = await blockRemote(page);
  await page.goto(`/#${id}`);
  await page.locator("[data-story]").waitFor();
  await assertSingleRoot(page, id);
  await page.evaluate(() => document.fonts.ready);
  const control = page.locator(`[data-story] ${selector}`).first();
  // Far from the control: stories sit at the top left of the page.
  await page.mouse.move(viewports[story.surface].width - 2, viewports[story.surface].height - 2);
  const idle = await look(control);
  await control.hover();
  return { idle, hovered: await look(control), blocked };
}

test.describe("with a mouse", () => {
  test.skip(!selected, "the buttons and fields story files are not in this run");

  for (const [id, selector] of CONTROLS) {
    test(`hover changes the look: ${id}`, async ({ page }) => {
      const { idle, hovered, blocked } = await openAndHover(page, id, selector);
      expect(hovered, "the hover look differs from the idle look").not.toEqual(idle);
      expect(blocked).toEqual([]);
    });
  }
});

test.describe("on a touch screen", () => {
  test.skip(!selected, "the buttons and fields story files are not in this run");
  test.use({ hasTouch: true, isMobile: true });

  test("the browser reports that it cannot hover", async ({ page }) => {
    await page.goto("/#buttons-admin-button-primary-default");
    await page.locator("[data-story]").waitFor();
    expect(await page.evaluate(() => matchMedia("(hover: hover)").matches)).toBe(false);
  });

  for (const [id, selector] of CONTROLS) {
    test(`a tap leaves no hover look behind: ${id}`, async ({ page }) => {
      const { idle, hovered, blocked } = await openAndHover(page, id, selector);
      expect(hovered, "hover does nothing without a pointer that can hover").toEqual(idle);
      expect(blocked).toEqual([]);
    });
  }
});
