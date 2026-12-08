import type { Page } from "@playwright/test";

import { expect, test } from "./fixtures/lockedBrowserTest";
import {
  fixture,
  numbersFixture,
  seedCompanyMapMoneyRails,
} from "./cofounder-map-fixtures";
import { installMockBridge } from "../helpers/bridge";
import { FEATURE_OVERRIDES_STORAGE_KEY } from "../helpers/features";
import { openSettings } from "../helpers/settings";
import { mapShellCofounderEnabledStorageKey } from "../../src/features/map-shell/mapShellLaunchState";

const DEFAULT_COMMUNITY_SCOPE = {
  id: "e2e-default-community",
  relayUrl: "ws://localhost:3000",
};

type LaunchSurfaceObservations = {
  legacy: string[];
  map: string[];
};

async function watchLaunchSurfaces(page: Page) {
  await page.addInitScript(() => {
    const legacySelectors = [
      '[data-testid="app-sidebar-layer"]',
      '[data-testid="app-sidebar"]',
      '[data-testid="community-rail"]',
      '[data-testid="home-inbox-list"]',
    ];
    const mapSelectors = [
      '[data-testid="map-shell-bar"]',
      '[data-testid="cofounder-company-map"]',
    ];
    const observations: LaunchSurfaceObservations = { legacy: [], map: [] };

    const recordMatches = (node: Node) => {
      if (!(node instanceof Element)) return;
      for (const selector of legacySelectors) {
        if (node.matches(selector) || node.querySelector(selector)) {
          observations.legacy.push(selector);
        }
      }
      for (const selector of mapSelectors) {
        if (node.matches(selector) || node.querySelector(selector)) {
          observations.map.push(selector);
        }
      }
    };

    new MutationObserver((records) => {
      for (const record of records) {
        for (const node of record.addedNodes) recordMatches(node);
      }
    }).observe(document, { childList: true, subtree: true });

    (
      window as Window & {
        __MAP_HOME_LAUNCH_SURFACES__?: LaunchSurfaceObservations;
      }
    ).__MAP_HOME_LAUNCH_SURFACES__ = observations;
  });
}

async function launchSurfaceObservations(
  page: Page,
): Promise<LaunchSurfaceObservations> {
  return page.evaluate(() => {
    return (
      (
        window as Window & {
          __MAP_HOME_LAUNCH_SURFACES__?: LaunchSurfaceObservations;
        }
      ).__MAP_HOME_LAUNCH_SURFACES__ ?? { legacy: [], map: [] }
    );
  });
}

async function seedMapHomeExperiment(page: Page) {
  await page.addInitScript((storageKey) => {
    const overrides = JSON.parse(
      window.localStorage.getItem(storageKey) ?? "{}",
    ) as Record<string, boolean>;
    overrides.map_home = true;
    window.localStorage.setItem(storageKey, JSON.stringify(overrides));
  }, FEATURE_OVERRIDES_STORAGE_KEY);
}

test("default map layout opens the sidebar immediately and never mounts the map", async ({
  page,
}) => {
  await watchLaunchSurfaces(page);
  await installMockBridge(
    page,
    {
      ...fixture({ enabled: true }),
      cofounderSettingsReadDelaysMs: [10_000],
    },
    { seedPreviewFeatures: false },
  );
  await page.setViewportSize({ width: 1440, height: 900 });
  const startedAt = Date.now();
  await page.goto("/#/");

  expect(
    await page.evaluate(
      (key) => window.localStorage.getItem(key),
      FEATURE_OVERRIDES_STORAGE_KEY,
    ),
  ).toBeNull();
  await expect(page.getByTestId("app-sidebar")).toBeVisible({
    timeout: 7_500,
  });
  expect(Date.now() - startedAt).toBeLessThan(8_000);
  await expect(page.getByTestId("map-shell-launch-frame")).toHaveCount(0);
  await expect(page.getByTestId("map-shell-bar")).toHaveCount(0);
  await expect(page.getByTestId("cofounder-company-map")).toHaveCount(0);
  expect((await launchSurfaceObservations(page)).map).toEqual([]);
});

test("with the experiment on, the map never flashes the sidebar while settings are delayed", async ({
  page,
}) => {
  await seedMapHomeExperiment(page);
  await watchLaunchSurfaces(page);
  await installMockBridge(
    page,
    {
      ...fixture({ enabled: true }),
      cofounderSettingsReadDelaysMs: [2_000],
    },
    { seedPreviewFeatures: false },
  );
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/#/");

  expect(
    await page.evaluate(
      (key) => window.localStorage.getItem(key),
      FEATURE_OVERRIDES_STORAGE_KEY,
    ),
  ).toContain('"map_home":true');
  await expect(page.getByTestId("map-shell-launch-frame")).toBeVisible();
  expect((await launchSurfaceObservations(page)).legacy).toEqual([]);

  await expect(page.getByTestId("cofounder-company-map")).toBeVisible({
    timeout: 15_000,
  });
  await expect(page.getByTestId("map-shell-bar")).toBeVisible();
  expect((await launchSurfaceObservations(page)).legacy).toEqual([]);
});

test("with the experiment on, cached co-founder settings keep the map after reads fail", async ({
  page,
}) => {
  await seedMapHomeExperiment(page);
  await watchLaunchSurfaces(page);
  await page.addInitScript((storageKey) => {
    window.localStorage.setItem(storageKey, "true");
  }, mapShellCofounderEnabledStorageKey(DEFAULT_COMMUNITY_SCOPE));
  await installMockBridge(
    page,
    {
      ...fixture({ enabled: true }),
      cofounderSettingsReadErrors: [
        "intentional co-founder settings read failure",
        "intentional co-founder settings read failure",
      ],
    },
    { seedPreviewFeatures: false },
  );
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/#/");

  await expect(page.getByTestId("map-shell-bar")).toBeVisible();
  await expect(page.getByTestId("cofounder-company-map")).toBeVisible({
    timeout: 15_000,
  });
  await expect
    .poll(() =>
      page.evaluate(() => {
        const config = (
          window as Window & {
            __BUZZ_E2E__?: {
              mock?: { cofounderSettingsReadErrors?: string[] };
            };
          }
        ).__BUZZ_E2E__;
        return config?.mock?.cofounderSettingsReadErrors?.length ?? -1;
      }),
    )
    .toBe(0);
  await expect(page.getByTestId("cofounder-company-map")).toBeVisible();
  expect((await launchSurfaceObservations(page)).legacy).toEqual([]);
});

test("first co-founder settings failure falls back to the legacy shell", async ({
  page,
}) => {
  await seedMapHomeExperiment(page);
  await watchLaunchSurfaces(page);
  await installMockBridge(
    page,
    {
      ...fixture({ enabled: true }),
      cofounderSettingsReadDelaysMs: [200],
      cofounderSettingsReadErrors: [
        "intentional first co-founder settings read failure",
        "intentional retry co-founder settings read failure",
      ],
    },
    { seedPreviewFeatures: false },
  );
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/#/");

  await expect(page.getByTestId("map-shell-launch-frame")).toBeVisible();
  await expect(page.getByTestId("app-sidebar")).toBeVisible({
    timeout: 15_000,
  });
  await expect
    .poll(() =>
      page.evaluate(() => {
        const config = (
          window as Window & {
            __BUZZ_E2E__?: {
              mock?: { cofounderSettingsReadErrors?: string[] };
            };
          }
        ).__BUZZ_E2E__;
        return config?.mock?.cofounderSettingsReadErrors?.length ?? -1;
      }),
    )
    .toBe(0);
  await expect(page.getByTestId("map-shell-launch-frame")).toHaveCount(0);
  await expect(page.getByTestId("map-shell-bar")).toHaveCount(0);
  await expect(page.getByTestId("cofounder-company-map")).toHaveCount(0);
  expect((await launchSurfaceObservations(page)).map).toEqual([]);
});

test("co-founder mode off settles on the legacy shell without mounting the map", async ({
  page,
}) => {
  await seedMapHomeExperiment(page);
  await watchLaunchSurfaces(page);
  await installMockBridge(
    page,
    {
      ...fixture({ enabled: false }),
      cofounderSettingsReadDelaysMs: [200],
    },
    { seedPreviewFeatures: false },
  );
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/#/");

  await expect(page.getByTestId("map-shell-launch-frame")).toBeVisible();
  await expect(page.getByTestId("app-sidebar")).toBeVisible({
    timeout: 15_000,
  });
  await expect(page.getByTestId("map-shell-bar")).toHaveCount(0);
  await expect(page.getByTestId("cofounder-company-map")).toHaveCount(0);
  expect((await launchSurfaceObservations(page)).map).toEqual([]);
});

test("the experiment switch changes the layout and the sidebar count matches the map button", async ({
  page,
}) => {
  await seedCompanyMapMoneyRails(page);
  await installMockBridge(
    page,
    {
      ...fixture({
        enabled: true,
        includeScout: true,
        numbers: numbersFixture(true),
      }),
    },
    { seedPreviewFeatures: false },
  );
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/#/");
  await expect(page.getByTestId("app-sidebar")).toBeVisible();

  const needsYouBadge = page.getByTestId("sidebar-needs-you-count");
  await expect(needsYouBadge).toBeVisible();
  const count = Number(await needsYouBadge.innerText());
  expect(count).toBeGreaterThan(0);

  await openSettings(page, "experimental");
  const mapLayoutSwitch = page.getByTestId("feature-toggle-map_home");
  await expect(mapLayoutSwitch).toHaveAttribute("aria-checked", "false");
  await mapLayoutSwitch.click();
  await page.goto("/#/");
  await expect(page.getByTestId("cofounder-company-map")).toBeVisible({
    timeout: 15_000,
  });
  await expect(
    page.getByTestId("map-shell-needs-you").filter({ visible: true }),
  ).toHaveAttribute("aria-label", `${count} need you`);

  await openSettings(page, "experimental");
  await expect(mapLayoutSwitch).toHaveAttribute("aria-checked", "true");
  await mapLayoutSwitch.click();
  await page.goto("/#/");
  await expect(page.getByTestId("app-sidebar")).toBeVisible();
  await expect(page.getByTestId("map-shell-bar")).toHaveCount(0);
});

test("Needs you opens from the expanded sidebar with a pointer", async ({
  page,
}) => {
  await installMockBridge(page, fixture({ enabled: true }), {
    seedPreviewFeatures: false,
  });
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/#/");

  await page.getByTestId("sidebar-needs-you").click();
  await expect(page.getByTestId("cofounder-needs-you-screen")).toBeVisible();
  await expect(page).toHaveURL(/#\/today\/needs-you(?:\?|$)/);
});

test("Needs you opens from the expanded sidebar by keyboard", async ({
  page,
}) => {
  await installMockBridge(page, fixture({ enabled: true }), {
    seedPreviewFeatures: false,
  });
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/#/");

  const needsYouButton = page.getByTestId("sidebar-needs-you");
  await needsYouButton.focus();
  await needsYouButton.press("Enter");
  await expect(page.getByTestId("cofounder-needs-you-screen")).toBeVisible();
  await expect(page).toHaveURL(/#\/today\/needs-you(?:\?|$)/);
});

test("Needs you stays reachable in the collapsed rail with the same count", async ({
  page,
}) => {
  await seedCompanyMapMoneyRails(page);
  await installMockBridge(
    page,
    {
      ...fixture({
        enabled: true,
        includeScout: true,
        numbers: numbersFixture(true),
      }),
    },
    { seedPreviewFeatures: false },
  );
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/#/");

  const expandedCount = page.getByTestId("sidebar-needs-you-count");
  await expect(expandedCount).toBeVisible();
  const count = await expandedCount.innerText();
  await page.getByRole("button", { name: "Toggle Sidebar" }).click();

  const collapsedNeedsYou = page.getByTestId("sidebar-collapsed-needs-you");
  await expect(collapsedNeedsYou).toBeVisible();
  await expect(
    page.getByTestId("sidebar-collapsed-needs-you-count"),
  ).toHaveText(count);
  await collapsedNeedsYou.click();
  await expect(page.getByTestId("cofounder-needs-you-screen")).toBeVisible();
  await expect(page).toHaveURL(/#\/today\/needs-you(?:\?|$)/);
});
