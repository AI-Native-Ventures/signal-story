import { type Page, expect, test } from "@playwright/test";
import { assertSingleRoot, blockRemote, familySelected, viewports } from "./helpers.ts";

// Every disabled link in the library comes from one helper (src/buttons/link.ts). This spec runs it at all 11 sites: the
// disabled link is a focusable link for assistive technology that does nothing, and a modified click on an enabled link
// is left to the browser. The stories are gallery/stories/links.stories.tsx.

test.skip(!(await familySelected("links.stories.tsx")), "links.stories.tsx is not in this run");

const SITES = [
  ["button", "admin"],
  ["icon-button", "phone"],
  ["text-link", "admin"],
  ["row-link", "phone"],
  ["card-link", "phone"],
  ["list-row", "phone"],
  ["nav-item", "admin"],
  ["sub-nav-item", "admin"],
  ["tab-bar-item", "phone"],
  ["tab", "admin"],
  ["month-tile", "phone"],
] as const;

type Clicks = { __ssLinkClicks?: Record<string, number> };
const clicks = (page: Page, key: string) =>
  page.evaluate((k) => (window as unknown as Clicks).__ssLinkClicks?.[k] ?? 0, key);

async function open(page: Page, site: string, surface: "admin" | "phone") {
  await page.setViewportSize(viewports[surface]);
  const blocked = await blockRemote(page);
  const id = `links-live-${site}`;
  await page.goto(`/#${id}`);
  await page.locator("[data-story]").waitFor();
  await assertSingleRoot(page, id);
  await page.evaluate(() => document.fonts.ready);
  return blocked;
}

for (const [site, surface] of SITES) {
  test.describe(`disabled link: ${site}`, () => {
    test("is a link for assistive technology, dimmed, with no href, and Tab can land on it", async ({ page }) => {
      const blocked = await open(page, site, surface);
      const dimmed = page.getByRole("link", { name: new RegExp(`Dimmed ${site}`), disabled: true });
      await expect(dimmed).toHaveCount(1);
      await expect(dimmed).toHaveAttribute("role", "link");
      await expect(dimmed).toHaveAttribute("aria-disabled", "true");
      await expect(dimmed).toHaveAttribute("tabindex", "0");
      await expect(dimmed).not.toHaveAttribute("href", /.*/);
      // The enabled link is not announced as disabled.
      const enabled = page.getByRole("link", { name: new RegExp(`Open ${site}`) });
      await expect(enabled).toHaveCount(1);
      await expect(enabled).not.toHaveAttribute("aria-disabled", /.*/);
      // Tab: the enabled link first, the disabled one second.
      await page.keyboard.press("Tab");
      await expect(enabled).toBeFocused();
      await page.keyboard.press("Tab");
      await expect(dimmed).toBeFocused();
      expect(blocked).toEqual([]);
    });

    test("a click and Enter do nothing", async ({ page }) => {
      await open(page, site, surface);
      const dimmed = page.getByRole("link", { name: new RegExp(`Dimmed ${site}`), disabled: true });
      await dimmed.click({ force: true });
      await dimmed.focus();
      await page.keyboard.press("Enter");
      await page.keyboard.press("Space");
      expect(await clicks(page, `${site}:disabled`), "onClick never runs").toBe(0);
      expect(new URL(page.url()).hash, "the page did not navigate").toBe(`#links-live-${site}`);
      // The enabled link beside it still works, so the zero above is not a broken counter.
      await page.getByRole("link", { name: new RegExp(`Open ${site}`) }).click();
      expect(await clicks(page, `${site}:enabled`)).toBe(1);
    });

    test("a click on it is cancelled, and a modified click on the enabled link is not", async ({ page }) => {
      await open(page, site, surface);
      const verdicts = await page.evaluate((s) => {
        const links = [...document.querySelectorAll<HTMLElement>("[data-story] a")];
        const find = (text: string) => links.find((a) => (a.getAttribute("aria-label") ?? a.textContent ?? "").includes(text));
        const press = (el: HTMLElement | undefined, init: MouseEventInit) => {
          const event = new MouseEvent("click", { bubbles: true, cancelable: true, ...init });
          el?.dispatchEvent(event);
          return event.defaultPrevented;
        };
        return {
          disabledPlain: press(find(`Dimmed ${s}`), {}),
          // The page would follow `#<site>` in a new tab for a modified click; the gallery reloads on a hash change in this one.
          enabledCtrl: press(find(`Open ${s}`), { ctrlKey: true }),
          enabledMeta: press(find(`Open ${s}`), { metaKey: true }),
          enabledShift: press(find(`Open ${s}`), { shiftKey: true }),
        };
      }, site);
      expect(verdicts.disabledPlain, "a click on a disabled link is cancelled").toBe(true);
      expect(verdicts.enabledCtrl, "Ctrl-click is left to the browser").toBe(false);
      expect(verdicts.enabledMeta, "Cmd-click is left to the browser").toBe(false);
      expect(verdicts.enabledShift, "Shift-click is left to the browser").toBe(false);
    });
  });
}

test("a disabled NavItem keeps its aria-label (label in name)", async ({ page }) => {
  await open(page, "nav-item", "admin");
  await expect(page.getByRole("link", { name: "Dimmed nav-item, 5", disabled: true })).toHaveCount(1);
});
