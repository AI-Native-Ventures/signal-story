import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { expect, type Page } from "@playwright/test";

import { waitForAnimations } from "../helpers/animations";
import { installMockBridge } from "../helpers/bridge";
import {
  type WhatsAppNumbersMockOptions,
  NUMBERS_HORIZON_WABA,
  NUMBERS_WABA_BASHEER,
  NUMBERS_WABA_HORIZON_LAB,
  NUMBERS_WABA_SIGNAL_AND_STORY,
  NUMBERS_WABA_SIGNAL_STORY,
  NUMBER_HORIZON,
  NUMBER_SIGNAL_1,
} from "../helpers/whatsappNumbersMock";
import {
  OUTREACH_CHANNEL_ID,
  installWhatsAppRelayMock,
} from "../helpers/whatsappOutreach";
import { test } from "./cofounder-map-test";
import {
  fixture,
  seedCofounderTheme,
  seedCompanyMapBusiness,
  seedCompanyMapMoneyRails,
} from "./cofounder-map-fixtures";

/** The owner's real screen: the Map view at 1728x1117, light theme. */
const OWNER_VIEWPORT = { height: 1117, width: 1728 };
const CORNER_COTTAGE_WA_ID = "27725551188";

async function installMap(
  page: Page,
  start: "five" | "one",
  more: Partial<WhatsAppNumbersMockOptions> = {},
) {
  await seedCofounderTheme(page, "light");
  await installMockBridge(
    page,
    {
      ...fixture(),
      referenceWorkspace: true,
      referenceWorkspaceOutreachBoard: true,
      referenceWorkspaceOutreachReady: true,
      referenceWorkspaceOutreachSidebar: true,
      visualChannels: [{ id: OUTREACH_CHANNEL_ID, name: "Outreach" }],
    },
    { previewFeatureOverrides: { map_home: true } },
  );
  await seedCompanyMapBusiness(page);
  await seedCompanyMapMoneyRails(page);
  await installWhatsAppRelayMock(page, {
    deskFixture: true,
    numbers: { start, othersIn: "same-account", ...more },
  });
  await page.emulateMedia({ colorScheme: "light" });
  await page.setViewportSize(OWNER_VIEWPORT);
}

async function openOutreachChats(page: Page) {
  await page.goto("/#/");
  await expect(page.getByTestId("cofounder-company-map")).toBeVisible();
  await page.getByTestId("cofounder-map-sales").click();
  await page.getByTestId("cofounder-map-job-sales-outreach").click();
  await expect(page.getByTestId("map-outreach-desk-header")).toBeVisible();
  await page.getByTestId("map-outreach-tab-chats").click();
  await expect(page.getByTestId("whatsapp-outreach")).toBeVisible();
}

async function capture(page: Page, name: string, keepScroll = false) {
  const directory = process.env.WA_NUMBERS_PROOF_DIR;
  if (!directory) return;
  mkdirSync(directory, { recursive: true });
  if (!keepScroll) await page.evaluate(() => window.scrollTo(0, 0));
  await waitForAnimations(page);
  await page.screenshot({
    animations: "disabled",
    path: join(directory, name),
  });
}

test.describe("several WhatsApp numbers in the Map view", () => {
  test("Settings lists the five numbers", async ({ page }) => {
    await installMap(page, "five");
    await page.goto("/#/settings?section=whatsapp");
    const settings = page.getByTestId("whatsapp-settings");
    await expect(settings).toBeVisible();
    await expect(settings.getByTestId(/^whatsapp-number-row-/u)).toHaveCount(5);
    await expect(
      settings.getByTestId("whatsapp-number-chip-e2e-conn-horizon"),
    ).toHaveText("Paused by Meta");
    await capture(page, "01-settings-numbers.png");
  });

  test("the Add numbers dialog lists what Meta shows", async ({ page }) => {
    await installMap(page, "one");
    await page.goto("/#/settings?section=whatsapp");
    const settings = page.getByTestId("whatsapp-settings");
    await settings.getByTestId("whatsapp-add-numbers").click();
    const dialog = page.getByTestId("whatsapp-add-numbers-dialog");
    await expect(
      dialog.getByRole("button", { name: "Connect 4 numbers" }),
    ).toBeEnabled();
    await expect(dialog.getByText("In Colony")).toBeVisible();
    expect(
      (
        await page.evaluate(
          () => window.__BUZZ_E2E_WHATSAPP_NUMBERS__?.calls.available,
        )
      )?.[0],
    ).toEqual({});
    expect(NUMBERS_HORIZON_WABA).toBeTruthy();
    await capture(page, "02-add-numbers-dialog.png");
  });

  test("the desk header pill opens the list of numbers on every desk tab", async ({
    page,
  }) => {
    await installMap(page, "five");
    await openOutreachChats(page);
    const header = page.getByTestId("map-outreach-desk-header");
    const pill = header.getByTestId("whatsapp-numbers-pill");
    await expect(pill).toHaveText("1 number paused");
    // One pill, not one per place that could show it.
    await expect(page.getByTestId("whatsapp-numbers-pill")).toHaveCount(1);

    await pill.click();
    const popover = page.getByTestId("whatsapp-numbers-popover");
    await expect(popover).toContainText("4 of 5 numbers sending");
    await expect(popover).toContainText(NUMBER_HORIZON);
    await expect(popover).toContainText("Paused by Meta");
    await expect(popover).toContainText("146 of 500");
    await capture(page, "03-pill-popover.png");

    await page.keyboard.press("Escape");
    await expect(popover).toHaveCount(0);
    await header.getByTestId("map-outreach-tab-pipeline").click();
    await expect(page.getByTestId("outreach-desk-pipeline")).toBeVisible();
    await expect(header.getByTestId("whatsapp-numbers-pill")).toHaveText(
      "1 number paused",
    );
  });

  test("the Chats composer names the number the chat sends from", async ({
    page,
  }) => {
    await installMap(page, "five");
    await openOutreachChats(page);
    await page.getByTestId(`whatsapp-contact-${CORNER_COTTAGE_WA_ID}`).click();
    await expect(page.getByTestId("whatsapp-reply-input")).toHaveAttribute(
      "placeholder",
      new RegExp(`^Message \\S.* from \\${NUMBER_SIGNAL_1}$`, "u"),
    );
    await capture(page, "04-chats-composer.png");
  });

  test("the real accounts: four ids pasted, found, connected, and the chips that follow", async ({
    page,
  }) => {
    await installMap(page, "one", { othersIn: "own-accounts" });
    await page.goto("/#/settings?section=whatsapp");
    const settings = page.getByTestId("whatsapp-settings");
    await settings.getByTestId("whatsapp-add-numbers").click();
    const dialog = page.getByTestId("whatsapp-add-numbers-dialog");
    await expect(dialog.getByTestId("whatsapp-add-nothing-more")).toBeVisible();
    await dialog.getByRole("button", { name: "Another Meta account" }).click();
    const ids = [
      NUMBERS_WABA_HORIZON_LAB,
      NUMBERS_WABA_SIGNAL_AND_STORY,
      NUMBERS_WABA_SIGNAL_STORY,
      NUMBERS_WABA_BASHEER,
    ];
    await dialog.getByLabel("WhatsApp account IDs").fill(ids.join("\n"));
    await capture(page, "05-another-account-four-ids.png");

    await dialog.getByRole("button", { name: "Look up" }).click();
    await expect(
      dialog.getByRole("button", { name: "Connect 4 numbers" }),
    ).toBeEnabled();
    await capture(page, "06-another-account-found.png");

    await dialog.getByRole("button", { name: "Connect 4 numbers" }).click();
    await expect(
      dialog.getByTestId("whatsapp-add-result-100000000000003"),
    ).toHaveText("12 templates copied");
    await capture(page, "07-after-connect-result.png");
    await dialog.getByTestId("whatsapp-add-done").click();
    await expect(dialog).toHaveCount(0);
  });

  test("Settings shows the chips of the real accounts", async ({ page }) => {
    await installMap(page, "five", {
      freshAccounts: true,
      othersIn: "own-accounts",
      numberOverrides: {
        "e2e-conn-signal-1": {
          sending: true,
          pauseReason: null,
          pauseDetail: null,
          quality: "GREEN",
          newChatsSentToday: 3,
          templatesApproved: 0,
        },
      },
    });
    await page.goto("/#/settings?section=whatsapp");
    const settings = page.getByTestId("whatsapp-settings");
    await expect(
      settings.getByTestId("whatsapp-number-chip-e2e-conn-signal-1"),
    ).toHaveText("No templates yet");
    await expect(
      settings.getByTestId("whatsapp-number-chip-e2e-conn-signal-2"),
    ).toHaveText("Add a card in Meta");
    await capture(page, "08-settings-real-chips.png");
  });

  test("each number shows X of Y today and the company banner is gone", async ({
    page,
  }) => {
    await installMap(page, "five", {
      othersIn: "own-accounts",
      perNumberCaps: true,
      redBanner: true,
    });
    await page.goto("/#/settings?section=whatsapp");
    const settings = page.getByTestId("whatsapp-settings");
    await expect(
      settings.getByTestId("whatsapp-number-row-e2e-conn-signal-1"),
    ).toContainText("38 of 100 today");
    await expect(
      settings.getByText("Quality rating is RED. Sending stopped."),
    ).toHaveCount(0);
    await capture(page, "09-numbers-x-of-y-today.png");
    // The Sending section below carries the total and no company cap field.
    await settings.locator("#wa-sending").scrollIntoViewIfNeeded();
    await expect(settings.getByTestId("whatsapp-daily-cap")).toHaveCount(0);
    await capture(page, "12-sending-total-no-banner.png", true);
  });

  test("the Daily cap dialog sets one number's cap", async ({ page }) => {
    await installMap(page, "five", {
      othersIn: "own-accounts",
      perNumberCaps: true,
    });
    await page.goto("/#/settings?section=whatsapp");
    const settings = page.getByTestId("whatsapp-settings");
    await settings
      .getByTestId("whatsapp-number-menu-e2e-conn-signal-1")
      .click({ delay: 80 });
    await expect(page.getByRole("menu")).toBeVisible();
    await waitForAnimations(page);
    await page.getByRole("menuitem", { name: "Daily cap" }).click();
    const dialog = page.getByTestId("whatsapp-number-cap-dialog");
    await expect(dialog).toBeVisible();
    await dialog.getByTestId("whatsapp-number-cap-input").fill("60");
    await capture(page, "10-daily-cap-dialog.png");
    await dialog.getByRole("button", { name: "Save" }).click();
    await expect(
      settings.getByTestId("whatsapp-number-row-e2e-conn-signal-1"),
    ).toContainText("38 of 60 today");
  });

  test("Templates picks a number and shows its own statuses", async ({
    page,
  }) => {
    await installMap(page, "five", {
      othersIn: "own-accounts",
      perNumberCaps: true,
      perNumberTemplates: true,
      approvedTemplates: { "e2e-conn-signal-2": ["hl_vb"] },
    });
    await page.goto("/#/settings?section=whatsapp");
    const settings = page.getByTestId("whatsapp-settings");
    const picker = settings.getByLabel("Templates for");
    await picker.selectOption("e2e-conn-signal-2");
    await expect(settings.getByText("✓ Approved", { exact: true })).toHaveCount(
      1,
    );
    await picker.scrollIntoViewIfNeeded();
    await capture(page, "11-templates-number-picker.png", true);
  });
});
