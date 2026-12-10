import { expect, test } from "@playwright/test";

import { installMockBridge } from "../helpers/bridge";
import {
  captureReskinState,
  seedReskinTheme,
} from "../helpers/reskinScreenshots";

// The relay behind "Colony" refuses this sign-in with the same text the real
// desktop backend returns when the identity is not a member.
const MEMBERSHIP_ERROR =
  "current identity is not a member of the business community";

const COLONY = {
  id: "community-colony",
  name: "Signal Story",
  relayUrl: "ws://localhost:3000",
  addedAt: "2026-01-01T00:00:00.000Z",
};
const COLONY_AI = {
  id: "community-colony-ai",
  name: "Signal Story AI",
  relayUrl: "ws://localhost:3001",
  addedAt: "2026-01-02T00:00:00.000Z",
};

// Seeds before the bridge is installed: React reads storage on mount, and the
// bridge is what triggers the mount.
async function seedCommunities(
  page: Page,
  communities: Array<Record<string, unknown>>,
  activeId: string,
) {
  await page.addInitScript(
    ({ list, active }) => {
      window.localStorage.setItem("buzz-communities", JSON.stringify(list));
      window.localStorage.setItem("buzz-active-community-id", active);
    },
    { list: communities, active: activeId },
  );
}

async function openWithFailingColony(
  page: Page,
  communities: Array<Record<string, unknown>>,
  options: { autoConnectDefaultRelay?: boolean; error?: string } = {},
) {
  const { error = MEMBERSHIP_ERROR, ...bridgeOptions } = options;
  await seedCommunities(page, communities, COLONY.id);
  await installMockBridge(
    page,
    { applyCommunityErrorByRelayUrl: { [COLONY.relayUrl]: error } },
    { skipCommunitySeed: true, ...bridgeOptions },
  );
  await page.goto("/");
  await expect(page.getByTestId("community-apply-error")).toBeVisible();
}

function readStorage(page: Page, key: string) {
  return page.evaluate((storageKey) => {
    return window.localStorage.getItem(storageKey);
  }, key);
}

test.describe("community connection error screen", () => {
  test.beforeEach(async ({ page }) => seedReskinTheme(page));

  test("captures connection recovery states at both review widths", async ({
    page,
  }) => {
    await openWithFailingColony(page, [COLONY, COLONY_AI]);
    const screen = page.getByTestId("community-apply-error");
    const capture = async (name: string) => {
      await captureReskinState(page, `community-error-${name}`);
    };

    await capture("switch-retry-edit-remove");
    await screen.getByRole("button", { name: "Retry" }).click();
    await expect(screen).toBeVisible();
    await capture("retry-result");

    await screen.getByRole("button", { name: /^Edit this community/ }).click();
    await expect(page.getByTestId("community-change-overlay")).toBeVisible();
    await expect(
      page.getByRole("heading", { name: "Change community" }),
    ).toBeVisible();
    await expect(page.getByLabel("Community address")).toBeVisible();
    await expect(
      page.getByText("Enter the address provided by the community owner."),
    ).toBeVisible();
    await capture("edit-overlay");
    await page.keyboard.press("Escape");

    const remove = screen.getByRole("button", {
      name: /^Remove community/,
    });
    await remove.focus();
    await page.keyboard.press("Space");
    await expect(
      screen.getByTestId("community-escape-remove-confirm-panel"),
    ).toBeVisible();
    await capture("remove-confirm");
  });

  test("a failed connection shows the host and opens or closes its technical details", async ({
    page,
  }) => {
    await openWithFailingColony(page, [COLONY, COLONY_AI], {
      error: "relay unreachable: connection refused",
    });
    const screen = page.getByTestId("community-apply-error");
    await expect(
      screen.getByRole("heading", { name: "Community connection failed" }),
    ).toBeVisible();
    await expect(
      screen.getByTestId("community-apply-error-message"),
    ).toContainText("Signal Story couldn’t reach Signal Story");
    const disclosure = screen.getByRole("button", {
      name: "Technical details",
    });
    // Open as the board draws it; the button closes and reopens it.
    await expect(disclosure).toHaveAttribute("aria-expanded", "true");
    await expect(
      screen.getByTestId("community-apply-error-details"),
    ).toContainText("Can't reach the relay.");
    await disclosure.click();
    await expect(disclosure).toHaveAttribute("aria-expanded", "false");
    await expect(
      screen.getByTestId("community-apply-error-details"),
    ).toHaveCount(0);
    await disclosure.press("Enter");
    await expect(disclosure).toHaveAttribute("aria-expanded", "true");
  });

  test("removes the failing community after an inline confirm and lands on the other one", async ({
    page,
  }) => {
    await openWithFailingColony(page, [COLONY, COLONY_AI]);
    const screen = page.getByTestId("community-apply-error");
    const remove = screen.getByRole("button", {
      name: /^Remove community/,
    });

    // Space opens the inline confirm, and focus moves to the safe choice.
    await remove.focus();
    await page.keyboard.press("Space");
    const panel = screen.getByTestId("community-escape-remove-confirm-panel");
    await expect(panel).toBeVisible();
    await expect(panel).toContainText("Remove Signal Story from this device?");
    await expect(
      screen.getByTestId("community-escape-remove-keep"),
    ).toBeFocused();

    // Escape cancels, returns focus to the trigger, and nothing was removed.
    await page.keyboard.press("Escape");
    await expect(panel).toHaveCount(0);
    await expect(remove).toBeFocused();
    expect(await readStorage(page, "buzz-communities")).toContain(COLONY.id);

    // The destructive button is reachable by keyboard and confirms with Enter.
    await page.keyboard.press("Enter");
    await expect(panel).toBeVisible();
    await page.keyboard.press("Tab");
    await expect(
      screen.getByTestId("community-escape-remove-confirm"),
    ).toBeFocused();
    await page.keyboard.press("Enter");

    await expect(page.getByTestId("community-apply-error")).toHaveCount(0);
    await expect(
      page.getByTestId("sidebar-profile-avatar-button"),
    ).toBeVisible();
    await expect
      .poll(() => readStorage(page, "buzz-active-community-id"))
      .toBe(COLONY_AI.id);
    await expect
      .poll(async () => {
        const raw = await readStorage(page, "buzz-communities");
        return (JSON.parse(raw ?? "[]") as Array<{ id: string }>).map(
          (community) => community.id,
        );
      })
      .toEqual([COLONY_AI.id]);
  });

  test("removing the only community lands on first-run setup, not an error", async ({
    page,
  }) => {
    await openWithFailingColony(page, [COLONY], {
      autoConnectDefaultRelay: true,
    });
    const screen = page.getByTestId("community-apply-error");

    // No other community: no empty switch list, and the copy does not point at one.
    await expect(screen.getByTestId("community-escape-switch")).toHaveCount(0);
    await expect(
      screen.getByTestId("community-apply-error-message"),
    ).toHaveText(
      "Ask an owner or admin of Signal Story to add you. Share this account code with them.",
    );
    await expect(screen.getByRole("button", { name: "Retry" })).toBeFocused();

    await screen.getByRole("button", { name: /^Remove community/ }).click();
    await screen.getByTestId("community-escape-remove-confirm").click();

    await expect(page.getByText("Join or create a community")).toBeVisible();
    await expect(page.getByTestId("community-choice-join")).toBeVisible();
    await expect(page.getByTestId("community-apply-error")).toHaveCount(0);
    await expect.poll(() => readStorage(page, "buzz-communities")).toBeNull();
    // Keeps a default-relay build from reconnecting the removed community.
    await expect
      .poll(() => readStorage(page, "buzz-community-discovery-after-leave"))
      .toBe("1");
  });
});
