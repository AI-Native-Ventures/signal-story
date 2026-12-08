import { expect, test } from "@playwright/test";
import type { Page } from "@playwright/test";

import {
  installMockBridge,
  openChannelBrowser,
  openCreateChannelDialog,
  openNewMessagePage,
} from "../helpers/bridge";
import { openProfileMenu, openSettings } from "../helpers/settings";
import {
  activeShell,
  openChannel,
  requestedShell,
  type Shell,
} from "../helpers/shell";
import { prepareMapShell } from "./mapShellTestSupport";

/**
 * The shell-agnostic helpers (helpers/shell.ts and the helpers that delegate
 * to it) behave the same in the sidebar shell and in the map shell. Each
 * describe block boots one shell explicitly, so both are covered in every run
 * whatever COLONY_E2E_SHELL says.
 */

async function boot(page: Page, shell: Shell) {
  if (shell === "map") {
    await prepareMapShell(page, {
      theme: "light",
      width: 1440,
      height: 900,
      featureEnabled: true,
    });
    return;
  }
  // Pin the legacy shell even when COLONY_E2E_SHELL=map asks for the other.
  await installMockBridge(page, undefined, {
    previewFeatureOverrides: { map_home: false },
  });
  await page.goto("/");
  await expect(page.getByTestId("app-sidebar")).toBeVisible();
}

for (const shell of ["sidebar", "map"] as const) {
  test.describe(`helpers in the ${shell} shell`, () => {
    // The sidebar block pins the legacy shell, which COLONY_E2E_SHELL=map
    // (rightly) refuses; CI runs it without the variable.
    test.skip(
      shell === "sidebar" && requestedShell() === "map",
      "pins the legacy shell",
    );
    test.beforeEach(async ({ page }) => {
      await boot(page, shell);
    });

    test("activeShell reports the shell that is up", async ({ page }) => {
      expect(await activeShell(page)).toBe(shell);
    });

    test("openChannel opens a channel by name", async ({ page }) => {
      await openChannel(page, "general");
      await expect(page.getByTestId("chat-title")).toHaveText("general");
    });

    test("openProfileMenu and openSettings reach Settings", async ({
      page,
    }) => {
      await openProfileMenu(page);
      await page.keyboard.press("Escape");
      await openSettings(page, "appearance");
      await expect(page.getByTestId("settings-panel-appearance")).toBeVisible();
    });

    test("openChannelBrowser opens the channel browser", async ({ page }) => {
      await openChannelBrowser(page);
      await expect(page.getByTestId("channel-browser-dialog")).toBeVisible();
    });

    test("openCreateChannelDialog opens the create dialog", async ({
      page,
    }) => {
      await openCreateChannelDialog(page);
      await expect(page.getByTestId("create-channel-dialog")).toBeVisible();
    });

    test("openNewMessagePage opens the new-message page", async ({ page }) => {
      await openNewMessagePage(page);
      await expect(page.getByTestId("new-message-page")).toBeVisible();
    });
  });
}

test("openChannel finds a chat by its map label", async ({ page }) => {
  await boot(page, "map");
  await openChannel(page, "scout-chat", { mapLabel: "Scout" });
  await expect(page.getByTestId("chat-title")).toContainText("Scout");
});

test("openChannel names the missing row when nothing matches", async ({
  page,
}) => {
  await boot(page, "map");
  await expect(openChannel(page, "no-such-channel")).rejects.toThrow(
    /no channel or chat named "no-such-channel"/,
  );
});
