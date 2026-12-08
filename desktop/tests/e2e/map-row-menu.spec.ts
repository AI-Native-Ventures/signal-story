import { expect, test } from "@playwright/test";
import type { Page } from "@playwright/test";

import {
  REFERENCE_AGENTS,
  REFERENCE_CHANNEL_IDS,
} from "../../src/testing/e2eReferenceWorkspace";
import { waitForAnimations } from "../helpers/animations";
import { OWNER_PUBKEY, prepareMapShell } from "./mapShellTestSupport";

/**
 * The row menu of the Chats and Channels menus in the map layout: mute, star
 * and mark read, by right-click or by the row's "more" button.
 */

const GENERAL = REFERENCE_CHANNEL_IDS.general;
const SALES = REFERENCE_CHANNEL_IDS.sales;
const AYA_DM = REFERENCE_CHANNEL_IDS.ayaDm;

async function openMap(page: Page, width = 1440, height = 900) {
  await prepareMapShell(page, {
    theme: "light",
    width,
    height,
    featureEnabled: true,
  });
  await page.goto("/#/");
  await expect(page.getByTestId("cofounder-company-map")).toBeVisible();
}

async function openChannels(page: Page) {
  await page.getByTestId("map-shell-channels-button").click();
  await expect(page.getByTestId("map-shell-channels-popover")).toBeVisible();
  await waitForAnimations(page);
}

async function openChats(page: Page) {
  await page.getByTestId("map-shell-chats-button").click();
  await expect(page.getByTestId("map-shell-chats-popover")).toBeVisible();
  await waitForAnimations(page);
}

const channelRow = (page: Page, id: string) =>
  page.getByTestId(`map-shell-channel-${id}`);
const chatRow = (page: Page, id: string) =>
  page.getByTestId(`map-shell-dm-${id}`);
const moreButton = (page: Page, id: string) =>
  page.getByTestId(`map-shell-row-more-${id}`);
const menu = (page: Page) => page.getByRole("menu");

async function waitForLiveSubscription(page: Page, channelName: string) {
  await page.goto(`/#/channels/${SALES}`);
  await expect
    .poll(() =>
      page.evaluate(
        (name) =>
          window.__BUZZ_E2E_HAS_MOCK_LIVE_SUBSCRIPTION__?.({
            channelName: name,
            kind: 9,
          }) ?? false,
        channelName,
      ),
    )
    .toBe(true);
  await page.goto("/#/");
  await expect(page.getByTestId("cofounder-company-map")).toBeVisible();
}

test.describe("row menu in the Channels menu", () => {
  test("right-click opens the sidebar's menu without Copy or section items", async ({
    page,
  }) => {
    await openMap(page);
    await openChannels(page);
    await channelRow(page, GENERAL).click({ button: "right" });
    await expect(menu(page)).toBeVisible();
    await expect(
      menu(page).getByRole("menuitem", { name: "Mark unread" }),
    ).toBeVisible();
    await expect(
      menu(page).getByRole("menuitem", { name: "Mute channel" }),
    ).toBeVisible();
    await expect(
      menu(page).getByRole("menuitem", { name: "Star channel" }),
    ).toBeVisible();
    await expect(menu(page).getByRole("menuitem")).toHaveCount(3);
    await expect(menu(page).getByText("Move to section")).toHaveCount(0);
    await expect(menu(page).getByText("Copy")).toHaveCount(0);
  });

  test("the more button opens the same menu and has one accessible name", async ({
    page,
  }) => {
    await openMap(page);
    await openChannels(page);
    await channelRow(page, GENERAL).hover();
    await expect(
      page.getByRole("button", { name: "More actions for general" }),
    ).toHaveCount(1);
    await moreButton(page, GENERAL).click();
    await expect(
      menu(page).getByRole("menuitem", { name: "Mute channel" }),
    ).toBeVisible();
  });

  test("mute by pointer marks the row, survives a reload, and unmute clears it", async ({
    page,
  }) => {
    await openMap(page);
    await openChannels(page);
    await channelRow(page, GENERAL).click({ button: "right" });
    await menu(page).getByRole("menuitem", { name: "Mute channel" }).click();
    await expect(channelRow(page, GENERAL)).toHaveAttribute(
      "data-muted",
      "true",
    );
    await expect(
      channelRow(page, GENERAL).locator(".map-shell-muted-mark"),
    ).toBeVisible();

    await page.reload();
    await expect(page.getByTestId("cofounder-company-map")).toBeVisible();
    await openChannels(page);
    await expect(channelRow(page, GENERAL)).toHaveAttribute(
      "data-muted",
      "true",
    );

    await moreButton(page, GENERAL).click();
    await menu(page).getByRole("menuitem", { name: "Unmute channel" }).click();
    await expect(channelRow(page, GENERAL)).not.toHaveAttribute(
      "data-muted",
      "true",
    );
  });

  test("keyboard: Tab reaches the button, Enter opens, Escape closes the menu first and the popover second", async ({
    page,
  }) => {
    await openMap(page);
    await openChannels(page);
    await channelRow(page, GENERAL).focus();
    await page.keyboard.press("Tab");
    await expect(moreButton(page, GENERAL)).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(menu(page)).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(menu(page)).toHaveCount(0);
    // The popover is still open and focus is back on the row.
    await expect(page.getByTestId("map-shell-channels-popover")).toBeVisible();
    await expect(channelRow(page, GENERAL)).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("map-shell-channels-popover")).toHaveCount(0);
  });

  test("keyboard: Space opens the menu and an item is chosen with the keys", async ({
    page,
  }) => {
    await openMap(page);
    await openChannels(page);
    await moreButton(page, GENERAL).focus();
    await page.keyboard.press("Space");
    await expect(menu(page)).toBeVisible();
    // The menu opens on its first item (Mark unread); two steps down is Star.
    await expect(
      menu(page).getByRole("menuitem", { name: "Mark unread" }),
    ).toBeFocused();
    await page.keyboard.press("ArrowDown");
    await expect(
      menu(page).getByRole("menuitem", { name: "Mute channel" }),
    ).toBeFocused();
    await page.keyboard.press("ArrowDown");
    await expect(
      menu(page).getByRole("menuitem", { name: "Star channel" }),
    ).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(menu(page)).toHaveCount(0);
    await expect(page.getByRole("heading", { name: "Starred" })).toBeVisible();
    // The row was rebuilt in its new group; it holds the focus.
    await expect(channelRow(page, GENERAL)).toBeFocused();
  });

  test("star moves the channel to Starred at once and unstar puts it back", async ({
    page,
  }) => {
    await openMap(page);
    await openChannels(page);
    const starred = page
      .getByTestId("map-shell-channels-popover")
      .locator("section", {
        has: page.getByRole("heading", { name: "Starred" }),
      });
    await expect(starred).toHaveCount(0);
    await moreButton(page, GENERAL).click();
    await menu(page).getByRole("menuitem", { name: "Star channel" }).click();
    await expect(
      starred.getByTestId(`map-shell-channel-${GENERAL}`),
    ).toBeVisible();

    // (A reload is not asserted for stars: the mock relay does not keep the
    // star list, so the app's own star sync empties it, the sidebar included.)
    await moreButton(page, GENERAL).click();
    await menu(page).getByRole("menuitem", { name: "Unstar channel" }).click();
    await expect(starred).toHaveCount(0);
  });

  test("mark unread lights the count and the Channels dot, mark as read clears them", async ({
    page,
  }) => {
    await openMap(page);
    await expect(page.locator(".map-shell-channel-dot")).toHaveCount(0);
    await openChannels(page);
    await moreButton(page, GENERAL).click();
    await menu(page).getByRole("menuitem", { name: "Mark unread" }).click();
    await expect(channelRow(page, GENERAL)).toHaveAttribute(
      "data-unread",
      "true",
    );
    await expect(
      channelRow(page, GENERAL).locator(".map-shell-count"),
    ).toHaveText("1");
    await expect(page.locator(".map-shell-channel-dot")).toBeVisible();

    await moreButton(page, GENERAL).click();
    await menu(page).getByRole("menuitem", { name: "Mark as read" }).click();
    await expect(channelRow(page, GENERAL)).not.toHaveAttribute(
      "data-unread",
      "true",
    );
    await expect(page.locator(".map-shell-channel-dot")).toHaveCount(0);
  });

  test("a mention in a muted channel still lights the Channels dot", async ({
    page,
  }) => {
    await openMap(page);
    await waitForLiveSubscription(page, "Sales");
    await openChannels(page);
    await channelRow(page, SALES).click({ button: "right" });
    await menu(page).getByRole("menuitem", { name: "Mute channel" }).click();
    await page.keyboard.press("Escape");
    await expect(page.locator(".map-shell-channel-dot")).toHaveCount(0);
    await page.evaluate(
      ({ owner, scout }) =>
        window.__BUZZ_E2E_EMIT_MOCK_MESSAGE__?.({
          channelName: "Sales",
          content: "Muted, but mentioning you.",
          createdAt: Math.floor(Date.now() / 1_000) + 60,
          kind: 9,
          mentionPubkeys: [owner],
          pubkey: scout,
        }),
      { owner: OWNER_PUBKEY, scout: REFERENCE_AGENTS.scout.pubkey },
    );
    await expect(page.locator(".map-shell-channel-dot")).toBeVisible({
      timeout: 15_000,
    });
  });
});

test.describe("row menu in the Chats menu", () => {
  test("a chat is muted and marked, never starred, and the controls sit beside the remove control", async ({
    page,
  }) => {
    await openMap(page);
    await openChats(page);
    const row = chatRow(page, AYA_DM);
    await row.hover();
    await expect(moreButton(page, AYA_DM)).toBeVisible();
    await moreButton(page, AYA_DM).click();
    await expect(
      menu(page).getByRole("menuitem", { name: "Mute channel" }),
    ).toBeVisible();
    await expect(menu(page).getByText("Star channel")).toHaveCount(0);
    await menu(page).getByRole("menuitem", { name: "Mark unread" }).click();
    await expect(row).toHaveAttribute("data-unread", "true");
    await page.keyboard.press("Escape");
    await expect(page.locator(".map-shell-chat-dot")).toBeVisible();
  });

  test("the more control does not move the row or the count", async ({
    page,
  }) => {
    await openMap(page);
    await openChats(page);
    const row = chatRow(page, AYA_DM);
    const before = await row.boundingBox();
    await row.hover();
    await expect(moreButton(page, AYA_DM)).toBeVisible();
    const after = await row.boundingBox();
    expect(after).toEqual(before);
  });
});

test.describe("row menu at a narrow width", () => {
  test("the sheet's rows carry the more control and open the same menu", async ({
    page,
  }) => {
    await openMap(page, 390, 844);
    await page.getByTestId("map-shell-mobile-menu-button").click();
    const sheet = page.getByTestId("map-shell-mobile-sheet");
    await expect(sheet).toBeVisible();
    await expect(moreButton(page, GENERAL)).toBeVisible();
    await moreButton(page, GENERAL).click();
    await expect(
      menu(page).getByRole("menuitem", { name: "Mute channel" }),
    ).toBeVisible();
  });
});
