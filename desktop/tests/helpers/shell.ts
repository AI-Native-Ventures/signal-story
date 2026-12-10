import { expect, type Page } from "@playwright/test";

/**
 * Navigation helpers for specs. Colony has one app shell, the sidebar; a spec
 * that reaches the app through these helpers does not repeat its test ids.
 */

/**
 * Wait until the app is up.
 *
 * `{ inboxHome: true }` is for specs that load `/` and also need the home
 * inbox on screen (the sidebar shell's landing page): it additionally asserts
 * `home-inbox-list`.
 */
export async function appReady(
  page: Page,
  options: { inboxHome?: boolean; timeout?: number } = {},
) {
  await expect(
    page.getByTestId("app-sidebar"),
    "the sidebar is not visible",
  ).toBeVisible({ timeout: 20_000 });
  if (options.inboxHome) {
    await expect(page.getByTestId("home-inbox-list")).toBeVisible({
      timeout: options.timeout,
    });
  }
}

/** Assert a channel is listed: its sidebar row is visible. */
export async function expectChannelListed(page: Page, name: string) {
  await appReady(page);
  await expect(page.getByTestId(`channel-${name}`)).toBeVisible();
}

/**
 * Open a channel or DM by the name its sidebar row has
 * (`data-testid="channel-<name>"`).
 */
export async function openChannel(page: Page, name: string) {
  await appReady(page);
  await page.getByTestId(`channel-${name}`).click();
}
