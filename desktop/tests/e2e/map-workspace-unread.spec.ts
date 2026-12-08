import { expect, test } from "@playwright/test";
import type { Page } from "@playwright/test";

import { REFERENCE_CHANNEL_IDS } from "../../src/testing/e2eReferenceWorkspace";
import { MAP_SHELL_WORKSPACES, prepareMapShell } from "./mapShellTestSupport";

/**
 * Other workspaces' unread in the map top bar's workspace switcher: a dot on
 * the workspace row, and a dot on the switcher's own button when any OTHER
 * workspace has unread. The mock relay answers the read-only observer per
 * relay URL (workspace one is ws://localhost:3000, workspace two :3001).
 */

const ONE = MAP_SHELL_WORKSPACES[0];
const TWO = MAP_SHELL_WORKSPACES[1];

const TWO_HAS_UNREAD = {
  [ONE.relayUrl]: { channelId: "obs-one-general", unread: false },
  [TWO.relayUrl]: { channelId: "obs-two-general", unread: true },
};
const NOBODY_HAS_UNREAD = {
  [ONE.relayUrl]: { channelId: "obs-one-general", unread: false },
  [TWO.relayUrl]: { channelId: "obs-two-general", unread: false },
};

async function openMap(
  page: Page,
  observedWorkspaces: typeof TWO_HAS_UNREAD,
  width = 1440,
  height = 900,
) {
  await prepareMapShell(page, {
    theme: "light",
    width,
    height,
    featureEnabled: true,
    workspaces: MAP_SHELL_WORKSPACES,
    observedWorkspaces,
  });
  await page.goto("/#/");
  await expect(page.getByTestId("map-shell-company")).toBeVisible();
}

/** How many times the observer has started a poll (its membership query). */
function observerPolls(page: Page) {
  return page.evaluate(
    () =>
      (
        (
          window as unknown as {
            __BUZZ_E2E_RELAY_FRAMES__?: { frame: unknown[] }[];
          }
        ).__BUZZ_E2E_RELAY_FRAMES__ ?? []
      ).filter(
        ({ frame }) =>
          frame[0] === "REQ" &&
          String(frame[1]).startsWith("observer-history-") &&
          JSON.stringify(frame[2]).includes('"kinds":[39002]'),
      ).length,
  );
}

async function openSwitcher(page: Page) {
  await page.getByTestId("map-shell-company").click();
  await expect(page.getByTestId("workspace-switcher-menu")).toBeVisible();
}

const row = (page: Page, id: string) =>
  page.getByTestId(`workspace-menu-item-${id}`);

test("unread in another workspace lights the button and that workspace's row", async ({
  page,
}) => {
  await openMap(page, TWO_HAS_UNREAD);
  await expect(page.getByTestId("map-shell-company-unread-dot")).toBeVisible();
  await expect(page.getByTestId("map-shell-company")).toHaveAccessibleName(
    /other workspaces have unread/,
  );

  await openSwitcher(page);
  await expect(
    row(page, TWO.id).getByTestId("workspace-unread-dot"),
  ).toBeAttached();
  await expect(row(page, TWO.id)).toHaveAccessibleName(/, unread/);
  // The workspace you are in never shows one.
  await expect(
    row(page, ONE.id).getByTestId("workspace-unread-dot"),
  ).toHaveCount(0);
  await expect(row(page, ONE.id)).not.toHaveAccessibleName(/unread/);
});

test("no unread anywhere means no dots, after the observer has looked", async ({
  page,
}) => {
  await openMap(page, NOBODY_HAS_UNREAD);
  await expect.poll(() => observerPolls(page)).toBeGreaterThan(0);
  await page.waitForTimeout(1_000);
  await expect(page.getByTestId("map-shell-company-unread-dot")).toHaveCount(0);
  await openSwitcher(page);
  await expect(page.getByTestId("workspace-unread-dot")).toHaveCount(0);
});

test("going into the workspace with unread clears both dots, and leaving brings it back", async ({
  page,
}) => {
  await openMap(page, TWO_HAS_UNREAD);
  await expect(page.getByTestId("map-shell-company-unread-dot")).toBeVisible();

  await openSwitcher(page);
  const pollsBefore = await observerPolls(page);
  await row(page, TWO.id).click();
  await expect
    .poll(() =>
      page.evaluate(() =>
        window.localStorage.getItem("buzz-active-community-id"),
      ),
    )
    .toBe(TWO.id);
  await expect(page.getByTestId("map-shell-company")).toBeVisible();
  // The new workspace's observer starts clean and looks at workspace one.
  await expect.poll(() => observerPolls(page)).toBeGreaterThan(pollsBefore);
  await page.waitForTimeout(1_000);
  await expect(page.getByTestId("map-shell-company-unread-dot")).toHaveCount(0);
  await openSwitcher(page);
  await expect(page.getByTestId("workspace-unread-dot")).toHaveCount(0);

  // Workspace two still holds the unread: leaving it lights the dot again.
  const pollsAfter = await observerPolls(page);
  await row(page, ONE.id).click();
  await expect
    .poll(() =>
      page.evaluate(() =>
        window.localStorage.getItem("buzz-active-community-id"),
      ),
    )
    .toBe(ONE.id);
  await expect.poll(() => observerPolls(page)).toBeGreaterThan(pollsAfter);
  await expect(page.getByTestId("map-shell-company-unread-dot")).toBeVisible();
});

test("the observer polls once, not in a loop", async ({ page }) => {
  await openMap(page, TWO_HAS_UNREAD);
  await expect(page.getByTestId("map-shell-company-unread-dot")).toBeVisible();
  const polls = await observerPolls(page);
  await page.waitForTimeout(3_000);
  expect(await observerPolls(page)).toBe(polls);
});

test("the dot does not change the button's size or move anything beside it", async ({
  browser,
}) => {
  const withDot = await (await browser.newContext()).newPage();
  const without = await (await browser.newContext()).newPage();
  await openMap(withDot, TWO_HAS_UNREAD);
  await openMap(without, NOBODY_HAS_UNREAD);
  await expect(
    withDot.getByTestId("map-shell-company-unread-dot"),
  ).toBeVisible();
  await expect.poll(() => observerPolls(without)).toBeGreaterThan(0);
  await without.waitForTimeout(1_000);
  await expect(without.getByTestId("map-shell-company-unread-dot")).toHaveCount(
    0,
  );

  const measure = async (p: Page) => ({
    button: await p.getByTestId("map-shell-company").boundingBox(),
    name: await p
      .getByTestId("map-shell-company")
      .locator(".map-shell-company-name")
      .boundingBox(),
    mark: await p.getByTestId("map-shell-company-mark").boundingBox(),
  });
  expect(await measure(withDot)).toEqual(await measure(without));
  await withDot.context().close();
  await without.context().close();
});

test("on a phone the button and the sheet's row carry the dot", async ({
  page,
}) => {
  await openMap(page, TWO_HAS_UNREAD, 390, 844);
  await expect(page.getByTestId("map-shell-company-unread-dot")).toBeVisible();
  await page.getByTestId("map-shell-company").click();
  await expect(
    row(page, TWO.id).getByTestId("workspace-unread-dot"),
  ).toBeAttached();
  await expect(
    row(page, ONE.id).getByTestId("workspace-unread-dot"),
  ).toHaveCount(0);
});

/** Leave the map home for the Sales part, where the bar shows the Map button. */
async function goAway(page: Page) {
  await page.getByTestId("cofounder-map-sales").click();
  await expect(page.getByTestId("map-shell-map-button")).toBeVisible();
  await expect(page.getByTestId("map-shell-company")).toHaveCount(0);
}

test.describe("away from the map home", () => {
  test("the Map button carries the dot and the name says why", async ({
    page,
  }) => {
    await openMap(page, TWO_HAS_UNREAD);
    await goAway(page);
    await expect(page.getByTestId("map-shell-map-unread-dot")).toBeVisible();
    await expect(page.getByTestId("map-shell-map-button")).toHaveAccessibleName(
      "Company map, other workspaces have unread",
    );
  });

  test("no dot on the Map button when nobody has unread", async ({ page }) => {
    await openMap(page, NOBODY_HAS_UNREAD);
    await goAway(page);
    await expect.poll(() => observerPolls(page)).toBeGreaterThan(0);
    await page.waitForTimeout(1_000);
    await expect(page.getByTestId("map-shell-map-unread-dot")).toHaveCount(0);
    await expect(page.getByTestId("map-shell-map-button")).toHaveAccessibleName(
      "Company map",
    );
  });

  test("the dot does not change the Map button or move its label and chevron", async ({
    browser,
  }) => {
    const withDot = await (await browser.newContext()).newPage();
    const without = await (await browser.newContext()).newPage();
    await openMap(withDot, TWO_HAS_UNREAD);
    await openMap(without, NOBODY_HAS_UNREAD);
    await goAway(withDot);
    await goAway(without);
    await expect(withDot.getByTestId("map-shell-map-unread-dot")).toBeVisible();
    await expect.poll(() => observerPolls(without)).toBeGreaterThan(0);
    await without.waitForTimeout(1_000);
    await expect(without.getByTestId("map-shell-map-unread-dot")).toHaveCount(
      0,
    );

    const measure = async (p: Page) => {
      const button = p.getByTestId("map-shell-map-button");
      return {
        button: await button.boundingBox(),
        mark: await button.locator(".map-shell-map-mark").boundingBox(),
        label: await button.locator("span").first().boundingBox(),
        chevron: await button.locator("svg").last().boundingBox(),
      };
    };
    expect(await measure(withDot)).toEqual(await measure(without));
    await withDot.context().close();
    await without.context().close();
  });

  test("one observer serves home and away: going home adds no poll", async ({
    page,
  }) => {
    await openMap(page, TWO_HAS_UNREAD);
    await expect(
      page.getByTestId("map-shell-company-unread-dot"),
    ).toBeVisible();
    await goAway(page);
    await expect(page.getByTestId("map-shell-map-unread-dot")).toBeVisible();
    const polls = await observerPolls(page);

    await page.getByTestId("map-shell-map-button").click();
    await expect(page.getByTestId("map-shell-company")).toBeVisible();
    await expect(
      page.getByTestId("map-shell-company-unread-dot"),
    ).toBeVisible();
    await page.waitForTimeout(2_000);
    expect(await observerPolls(page)).toBe(polls);
  });

  test("entering the unread workspace clears the dot away from home too", async ({
    page,
  }) => {
    await openMap(page, TWO_HAS_UNREAD);
    await goAway(page);
    await expect(page.getByTestId("map-shell-map-unread-dot")).toBeVisible();

    await page.getByTestId("map-shell-map-button").click();
    await openSwitcher(page);
    const pollsBefore = await observerPolls(page);
    await row(page, TWO.id).click();
    await expect
      .poll(() =>
        page.evaluate(() =>
          window.localStorage.getItem("buzz-active-community-id"),
        ),
      )
      .toBe(TWO.id);
    await expect.poll(() => observerPolls(page)).toBeGreaterThan(pollsBefore);
    await page.waitForTimeout(1_000);
    await goAway(page);
    await page.waitForTimeout(500);
    await expect(page.getByTestId("map-shell-map-unread-dot")).toHaveCount(0);
  });

  test("on a phone the Map button keeps its width and carries the dot", async ({
    page,
  }) => {
    await openMap(page, TWO_HAS_UNREAD, 390, 844);
    // The phone's map lists parts as cards; a channel is the plain way away.
    await page.evaluate((id) => {
      window.location.hash = `#/channels/${id}`;
    }, REFERENCE_CHANNEL_IDS.general);
    await expect(page.getByTestId("map-shell-map-button")).toBeVisible();
    await expect(page.getByTestId("map-shell-map-unread-dot")).toBeVisible();
    const box = await page.getByTestId("map-shell-map-button").boundingBox();
    expect(box?.width).toBe(44);
    // Label and chevron stay hidden on a phone, with the dot present.
    await expect(
      page.getByTestId("map-shell-map-button").locator("span").first(),
    ).toBeHidden();
    await expect(
      page.getByTestId("map-shell-map-button").locator("svg").last(),
    ).toBeHidden();
  });
});
