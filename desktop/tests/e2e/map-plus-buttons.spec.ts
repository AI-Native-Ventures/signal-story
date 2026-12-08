import { expect, test } from "@playwright/test";
import type { Page } from "@playwright/test";

import { REFERENCE_CHANNEL_IDS } from "../../src/testing/e2eReferenceWorkspace";
import { waitForAnimations } from "../helpers/animations";
import { prepareMapShell } from "./mapShellTestSupport";

/**
 * The "+" on the Channels and Chats menu headings in the map layout: the
 * sidebar's own "+" (Browse channels, New message), on the heading's line.
 */

const GENERAL = REFERENCE_CHANNEL_IDS.general;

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
  await expect(page.getByTestId(`map-shell-channel-${GENERAL}`)).toBeVisible();
  await waitForAnimations(page);
}

async function openChats(page: Page) {
  await page.getByTestId("map-shell-chats-button").click();
  await expect(page.getByTestId("map-shell-chats-popover")).toBeVisible();
  await waitForAnimations(page);
}

const channelsPlus = (page: Page) =>
  page.getByTestId("map-shell-channels-plus");
const chatsPlus = (page: Page) => page.getByTestId("map-shell-chats-plus");

test.describe("the + on the Channels heading", () => {
  test("has the sidebar's name and tooltip, and sits on the heading's line", async ({
    page,
  }) => {
    await openMap(page);
    await openChannels(page);
    const plus = channelsPlus(page);
    await expect(plus).toHaveAccessibleName("Browse channels");
    await expect(plus).toHaveAttribute("title", "Browse channels");
    const heading = page
      .getByTestId("map-shell-channels-popover")
      .getByRole("heading", { name: "Channels" });
    const headingBox = await heading.boundingBox();
    const plusBox = await plus.boundingBox();
    const rowBox = await page
      .getByTestId(`map-shell-channel-${GENERAL}`)
      .boundingBox();
    expect(headingBox && plusBox && rowBox).toBeTruthy();
    // On the heading's own line: the centres sit within a pixel or two.
    const headingMid = headingBox!.y + headingBox!.height / 2;
    const plusMid = plusBox!.y + plusBox!.height / 2;
    expect(Math.abs(headingMid - plusMid)).toBeLessThanOrEqual(2);
    // No new row: the heading's wrapper is exactly as tall as the heading.
    const wrapper = page
      .getByTestId("map-shell-channels-popover")
      .locator(".map-shell-group-heading-row")
      .first();
    expect((await wrapper.boundingBox())!.height).toBeCloseTo(
      headingBox!.height,
      0,
    );
    // The right edge lines up with the rows' more controls below.
    await page.getByTestId(`map-shell-channel-${GENERAL}`).hover();
    const moreBox = await page
      .getByTestId(`map-shell-row-more-${GENERAL}`)
      .boundingBox();
    const plusCentre = plusBox!.x + plusBox!.width / 2;
    const moreCentre = moreBox!.x + moreBox!.width / 2;
    expect(Math.abs(plusCentre - moreCentre)).toBeLessThanOrEqual(1.5);
  });

  test("pointer: opens the channel browser, where a channel is created and listed", async ({
    page,
  }) => {
    await openMap(page);
    await openChannels(page);
    await channelsPlus(page).click();
    await expect(page.getByTestId("channel-browser-dialog")).toBeVisible();
    // The popover gave way to the dialog.
    await expect(page.getByTestId("map-shell-channels-popover")).toHaveCount(0);

    const name = `plus-created-${Date.now()}`;
    await page.getByTestId("channel-browser-search").fill(name);
    await page.getByTestId("channel-browser-create-row").click();
    await page.getByTestId("create-channel-submit").click();
    await expect(page.getByTestId("channel-browser-dialog")).toHaveCount(0);
    // The app lands in the new channel, and the Channels menu lists it.
    await expect(page.getByTestId("chat-title")).toHaveText(name);
    await openChannels(page);
    await expect(
      page.getByTestId("map-shell-channels-popover").getByText(name),
    ).toBeVisible();
  });

  test("keyboard: Tab reaches it and Enter opens the browser", async ({
    page,
  }) => {
    await openMap(page);
    await openChannels(page);
    await channelsPlus(page).focus();
    await expect(channelsPlus(page)).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("channel-browser-dialog")).toBeVisible();
  });
});

test.describe("the + on the Chats heading", () => {
  test("has the sidebar's name and tooltip, and sits on the heading's line", async ({
    page,
  }) => {
    await openMap(page);
    await openChats(page);
    const plus = chatsPlus(page);
    await expect(plus).toHaveAccessibleName("New message");
    await expect(plus).toHaveAttribute("title", "New message");
    const heading = page
      .getByTestId("map-shell-chats-popover")
      .getByRole("heading", { name: "Your team" });
    const headingBox = await heading.boundingBox();
    const plusBox = await plus.boundingBox();
    const headingMid = headingBox!.y + headingBox!.height / 2;
    const plusMid = plusBox!.y + plusBox!.height / 2;
    expect(Math.abs(headingMid - plusMid)).toBeLessThanOrEqual(2);
  });

  test("pointer: opens the new-message page", async ({ page }) => {
    await openMap(page);
    await openChats(page);
    await chatsPlus(page).click();
    await expect.poll(() => new URL(page.url()).hash).toMatch(/messages\/new/);
    await expect(page.getByTestId("map-shell-chats-popover")).toHaveCount(0);
  });

  test("keyboard: Enter on it opens the new-message page", async ({ page }) => {
    await openMap(page);
    await openChats(page);
    await chatsPlus(page).focus();
    await page.keyboard.press("Space");
    await expect.poll(() => new URL(page.url()).hash).toMatch(/messages\/new/);
  });
});

test.describe("the + at a narrow width", () => {
  test("the sheet's Channels and Chats headings carry them", async ({
    page,
  }) => {
    await openMap(page, 390, 844);
    await page.getByTestId("map-shell-mobile-menu-button").click();
    await expect(page.getByTestId("map-shell-mobile-sheet")).toBeVisible();
    await expect(channelsPlus(page)).toHaveAccessibleName("Browse channels");
    await expect(chatsPlus(page)).toHaveAccessibleName("New message");
    await channelsPlus(page).click();
    await expect(page.getByTestId("channel-browser-dialog")).toBeVisible();
  });
});
