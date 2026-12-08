import { expect, type Page } from "@playwright/test";

/**
 * Shell-agnostic navigation for specs.
 *
 * Colony has two app shells: the legacy sidebar and the map shell (top bar
 * with Channels and Chats menus). A spec that reaches the app only through
 * these helpers passes in BOTH, so specs can move group by group and the
 * eventual flip only changes a default.
 *
 * Running a spec in the map shell without editing it
 * --------------------------------------------------
 * Set `COLONY_E2E_SHELL=map` and run the spec as usual:
 *
 *   COLONY_E2E_SHELL=map pnpm exec playwright test --project=smoke \
 *     tests/e2e/some.spec.ts
 *
 * `installBridge` (helpers/bridge.ts) then seeds `map_home: true` instead of
 * `false` and answers the launch gate's remembered "co-founder on" flag with
 * true when nothing stored one (the map shell needs both). Anything a spec passes
 * explicitly still wins: `previewFeatureOverrides.map_home`, and co-founder
 * settings published by its mock (`mock.cofounderSettings`). Unset the
 * variable (or set `sidebar`) for the legacy shell, which stays the default.
 * Under the variable, `activeShell` throws if the sidebar is on screen (the
 * spec pins the legacy shell, or boots before any shell exists, as the
 * first-run flows do), so such a spec fails loudly instead of passing without
 * ever touching the map shell.
 */

export type Shell = "sidebar" | "map";

/** The shell the environment asks for. The legacy sidebar is the default. */
export function requestedShell(): Shell {
  return process.env.COLONY_E2E_SHELL === "map" ? "map" : "sidebar";
}

/**
 * Which shell is on screen right now. Waits for either to appear.
 *
 * Under COLONY_E2E_SHELL=map it waits for the map shell's bar instead: the
 * sidebar can flash for a moment while the community boots, and a spec that
 * really stays in the sidebar (it pins the legacy shell, or boots before any
 * shell exists, as the first-run flows do) must fail loudly rather than pass
 * without ever touching the map shell.
 */
export async function activeShell(page: Page): Promise<Shell> {
  const bar = page.getByTestId("map-shell-bar");
  const sidebar = page.getByTestId("app-sidebar");
  if (requestedShell() === "map") {
    try {
      await expect(bar).toBeVisible({ timeout: 20_000 });
    } catch (error) {
      if (await sidebar.isVisible()) {
        throw new Error(
          "COLONY_E2E_SHELL=map but the sidebar shell is on screen: this spec pins the legacy shell or boots before any shell exists.",
        );
      }
      throw error;
    }
    return "map";
  }
  await expect(
    bar.or(sidebar).first(),
    "neither the map shell bar nor the sidebar is visible",
  ).toBeVisible({ timeout: 20_000 });
  return (await bar.count()) > 0 ? "map" : "sidebar";
}

/**
 * Wait until the app is up in whichever shell is active.
 *
 * `{ inboxHome: true }` is for specs that load `/` and also need the legacy
 * home inbox on screen (the sidebar shell's landing page): in the sidebar it
 * additionally asserts `home-inbox-list`, exactly what such a spec waited for
 * before; the map shell has no inbox, so there it only waits for the top bar.
 */
export async function appReady(
  page: Page,
  options: { inboxHome?: boolean; timeout?: number } = {},
) {
  const shell = await activeShell(page);
  if (shell === "sidebar" && options.inboxHome) {
    await expect(page.getByTestId("home-inbox-list")).toBeVisible({
      timeout: options.timeout,
    });
  }
}

/**
 * Assert a channel is listed. Sidebar: its row is visible. Map shell: its row
 * is in the Channels menu (opened, checked, and closed again).
 */
export async function expectChannelListed(page: Page, name: string) {
  if ((await activeShell(page)) === "sidebar") {
    await expect(page.getByTestId(`channel-${name}`)).toBeVisible();
    return;
  }
  const channels = await openMapMenu(page, "channels");
  await expect(
    channels
      .getByTestId(/^map-shell-channel-/)
      .filter({ has: page.getByText(name, { exact: true }) })
      .first(),
  ).toBeVisible();
  await closeMapMenu(page, "channels");
}

/** Open the map shell's Channels or Chats menu if it is not already open. */
/** Close a map shell menu and wait for its exit animation to finish. */
export async function closeMapMenu(page: Page, menu: "channels" | "chats") {
  const popover = page.getByTestId(`map-shell-${menu}-popover`);
  if (await popover.isVisible()) await page.keyboard.press("Escape");
  await expect(popover).toBeHidden();
}

export async function openMapMenu(page: Page, menu: "channels" | "chats") {
  const popover = page.getByTestId(`map-shell-${menu}-popover`);
  if (!(await popover.isVisible())) {
    await page.getByTestId(`map-shell-${menu}-button`).click();
  }
  await expect(popover).toBeVisible();
  return popover;
}

/**
 * Open a channel or DM by the name its sidebar row has
 * (`data-testid="channel-<name>"`).
 *
 * Sidebar: click that row. Map shell: open the Channels menu and click the row
 * with that name; if there is none, the Chats menu. A DM's map row shows the
 * person's label, not the channel name, so pass `mapLabel` for those
 * (for example `openChannel(page, "alice-tyler", { mapLabel: "Alice" })`).
 */
export async function openChannel(
  page: Page,
  name: string,
  options: { mapLabel?: string } = {},
) {
  const shell = await activeShell(page);
  if (shell === "sidebar") {
    await page.getByTestId(`channel-${name}`).click();
    return;
  }

  const label = options.mapLabel ?? name;
  // The map menus open on hover as well as on click, so a fast pointer can
  // race them (the menu closes under the pointer). Retry the whole
  // open-and-click until it lands.
  await expect(async () => {
    if (await clickMapRow(page, "channels", /^map-shell-channel-/, label))
      return;
    if (await clickMapRow(page, "chats", /^map-shell-(dm|teammate|wa)-/, label))
      return;
    throw new Error(
      `no channel or chat named "${label}" in the map shell menus (a DM needs mapLabel)`,
    );
  }).toPass({ timeout: 12_000, intervals: [250, 500, 1_000] });
}

/** Open a map menu, click the row with this label, and wait for the menu to close. */
async function clickMapRow(
  page: Page,
  menu: "channels" | "chats",
  rowTestId: RegExp,
  label: string,
): Promise<boolean> {
  const popover = await openMapMenu(page, menu);
  const row = popover
    .getByTestId(rowTestId)
    .filter({ has: page.getByText(label, { exact: true }) })
    .first();
  if (!(await row.isVisible())) {
    await closeMapMenu(page, menu);
    return false;
  }
  await row.click({ timeout: 4_000 });
  // The menu closes with an exit animation; a following open must not mistake
  // the fading menu for an open one.
  await expect(popover).toBeHidden();
  return true;
}
