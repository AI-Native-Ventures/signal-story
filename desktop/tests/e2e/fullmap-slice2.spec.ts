import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { expect, type Page } from "@playwright/test";
import UPNG from "upng-js";

import { waitForAnimations } from "../helpers/animations";
import { installMockBridge } from "../helpers/bridge";
import { test } from "./cofounder-map-test";
import {
  AYA_PUBKEY,
  MAP_CHANNEL_ID,
  OWNER_PUBKEY,
  SCOUT_PUBKEY,
  fixture,
  seedCofounderTheme,
  seedCompanyMapBusiness,
  seedCompanyMapMoneyRails,
  seedCompanyMapWhatsApp,
} from "./cofounder-map-fixtures";
import { planeTreeCustomerRecord } from "../../src/testing/cofounderCustomerFixtures";
import { REFERENCE_PROSPECT_IDS } from "../../src/testing/e2eReferenceWorkspace";
import { installDiscoveryImageMocks } from "../helpers/discoveryImages";

type Theme = "dark" | "light";

type WorkspaceSeed = {
  addedAt: string;
  id: string;
  name: string;
  relayUrl: string;
};

const _MAP_WORKSPACES: WorkspaceSeed[] = [
  {
    addedAt: "2026-11-13T00:00:00.000Z",
    id: "fullmap-workspace-one",
    name: "Horizon Labs",
    relayUrl: "ws://localhost:3000",
  },
  {
    addedAt: "2026-11-13T00:01:00.000Z",
    id: "fullmap-workspace-two",
    name: "Second workspace",
    relayUrl: "ws://localhost:3001",
  },
];

const SALES_OUTREACH = `/channels/${MAP_CHANNEL_ID}?mapJob=sales%3AOutreach&whatsappDeskTab=needs-you`;
const SALES_PIPELINE = `/channels/${MAP_CHANNEL_ID}?mapJob=sales%3AOutreach&whatsappDeskTab=pipeline`;
const FIX1_OUTREACH_LIST_ID = "3f1a7000-0000-4000-9000-000000000001";
const primedPages = new WeakSet<Page>();
const SURFACE_BOOT_TIMEOUT_MS = 40_000;

function customerRecord() {
  return planeTreeCustomerRecord({
    ayaPubkey: AYA_PUBKEY,
    ownerPubkey: OWNER_PUBKEY,
    scoutPubkey: SCOUT_PUBKEY,
  });
}

async function installFullMap(
  page: Page,
  theme: Theme = "light",
  {
    mapHome = true,
    referenceOutreachBoard = false,
    seedClient = false,
    whatsappConnected = true,
    whatsappOutreachChannelId = MAP_CHANNEL_ID,
    workspaces,
  }: {
    mapHome?: boolean;
    referenceOutreachBoard?: boolean;
    seedClient?: boolean;
    whatsappConnected?: boolean;
    whatsappOutreachChannelId?: string | null;
    workspaces?: WorkspaceSeed[];
  } = {},
) {
  await seedCofounderTheme(page, theme);
  if (workspaces) {
    await page.addInitScript((seededWorkspaces) => {
      window.localStorage.setItem(
        "buzz-communities",
        JSON.stringify(seededWorkspaces),
      );
      window.localStorage.setItem(
        "buzz-active-community-id",
        seededWorkspaces[0]?.id ?? "",
      );
    }, workspaces);
  }
  await installMockBridge(
    page,
    {
      ...fixture(),
      ...(seedClient ? { companyCustomerRecords: [customerRecord()] } : {}),
      ...(referenceOutreachBoard
        ? {
            referenceWorkspace: true,
            referenceWorkspaceOutreachBoard: true,
            referenceWorkspaceOutreachReady: true,
            referenceWorkspaceOutreachSidebar: true,
          }
        : {}),
      visualChannels: [{ id: MAP_CHANNEL_ID, name: "Outreach" }],
    },
    {
      previewFeatureOverrides: { map_home: mapHome },
      skipCommunitySeed: Boolean(workspaces),
    },
  );
  await seedCompanyMapBusiness(page);
  await seedCompanyMapMoneyRails(page);
  await seedCompanyMapWhatsApp(
    page,
    whatsappOutreachChannelId,
    true,
    whatsappConnected,
  );
  await page.emulateMedia({ colorScheme: theme });
}

function currentRoute(page: Page): string {
  return new URL(page.url()).hash.slice(1);
}

function hashRoute(route: string): string {
  return `/#${route}`;
}

function windowContent(page: Page) {
  return page.locator(".map-canvas-route-window-content");
}

async function expectMapWindow(page: Page, depth: number) {
  const window = page.getByTestId("fullmap-window");
  await expect(window).toBeVisible({ timeout: 15_000 });
  await expect(window).toHaveAttribute("data-trail-depth", String(depth));
}

async function expectRoute(page: Page, route: string) {
  await expect.poll(() => currentRoute(page), { timeout: 15_000 }).toBe(route);
}

async function visitUntilSurfaceIsReady(page: Page, testId: string) {
  let lastError: unknown;
  for (let attempt = 0; attempt < 2; attempt += 1) {
    await page.goto("/#/");
    try {
      await expect(page.getByTestId(testId)).toBeVisible({
        timeout: SURFACE_BOOT_TIMEOUT_MS,
      });
      return;
    } catch (error) {
      lastError = error;
    }
  }
  throw lastError;
}

async function primeMap(page: Page) {
  if (primedPages.has(page)) return;
  await visitUntilSurfaceIsReady(page, "cofounder-company-map");
  primedPages.add(page);
}

async function openRoute(page: Page, route: string, depth = 0) {
  await primeMap(page);
  await page.goto(hashRoute(route));
  await expectMapWindow(page, depth);
}

/** Opens a lead from the Outreach desk as a deeper map window. */
async function openSalesLead(page: Page) {
  await openRoute(page, "/leads?mapJob=sales%3AOutreach");
  await expect(page.getByTestId("w10-leads-page")).toBeVisible({
    timeout: 15_000,
  });
  await windowContent(page)
    .getByRole("link", { name: "Review lead" })
    .first()
    .click();
  await expectMapWindow(page, 1);
  await expect(page.getByTestId("w10-prospect-page")).toBeVisible({
    timeout: 15_000,
  });
  await expect(page.getByTestId("fullmap-window-peek")).toBeVisible();
}

async function captureFix1Screen(
  page: Page,
  screenshotDir: string,
  name: string,
  testId: string,
  depth: number,
) {
  const screen = page.getByTestId(testId);
  await expect(screen).toBeVisible({ timeout: 15_000 });
  await expectMapWindow(page, depth);
  if (testId === "w10-discovery-page") {
    await expect(screen).toHaveAttribute("data-vertical-tags-loaded", "true");
  }
  await waitForAnimations(page);
  await page.screenshot({
    animations: "disabled",
    path: join(screenshotDir, `audit-${name}-1728x1117.png`),
  });
}

async function openSalesOutreach(page: Page) {
  await openRoute(page, SALES_OUTREACH);
  await expect(page.getByTestId("outreach-desk-needs-you")).toBeVisible({
    timeout: 15_000,
  });
}

async function openSalesView(
  page: Page,
  label: "Leads" | "Lists" | "Pipeline" | "Chats",
  route: string,
) {
  await windowContent(page)
    .getByRole("navigation", { name: "Outreach views" })
    .getByRole("link", { name: label })
    .click();
  await expectRoute(page, route);
  await expectMapWindow(page, 0);
}

async function openClosingDeskView(
  page: Page,
  view: "needs-you" | "pipeline" | "chats" | "discussion",
) {
  await openRoute(page, SALES_PIPELINE);
  if (view !== "pipeline") {
    await page.getByTestId(`map-outreach-tab-${view}`).click();
  }
  await expect(page.getByTestId(`map-outreach-tab-${view}`)).toHaveAttribute(
    "aria-current",
    "page",
  );
  await expectMapWindow(page, 0);
}

async function _waitForTheme(page: Page, theme: Theme) {
  await expect(page.locator("html")).toHaveAttribute(
    "data-buzz-theme",
    theme === "dark" ? "buzz-dark" : "buzz",
  );
}

type OutreachDeskGeometry = {
  header: { height: number; left: number; top: number; width: number };
  tabs: { height: number; left: number; top: number; width: number };
};

async function outreachDeskGeometry(page: Page): Promise<OutreachDeskGeometry> {
  const window = page.getByTestId("fullmap-window");
  const [header, tabs] = await Promise.all([
    window.getByTestId("map-outreach-desk-header").boundingBox(),
    window.getByTestId("map-outreach-desk-tabs").boundingBox(),
  ]);
  if (!header || !tabs) throw new Error("Expected a measurable Outreach frame");
  return {
    header: {
      height: Math.round(header.height),
      left: Math.round(header.x),
      top: Math.round(header.y),
      width: Math.round(header.width),
    },
    tabs: {
      height: Math.round(tabs.height),
      left: Math.round(tabs.x),
      top: Math.round(tabs.y),
      width: Math.round(tabs.width),
    },
  };
}

async function expectOutreachDeskFrame(
  page: Page,
  active: "needs-you" | "leads" | "lists" | "pipeline" | "chats" | "discussion",
  expectedGeometry?: OutreachDeskGeometry,
) {
  const header = page.getByTestId("map-outreach-desk-header");
  const tabs = page.getByTestId("map-outreach-desk-tabs");
  await expect(header).toBeVisible({ timeout: 15_000 });
  await expect(
    windowContent(page).getByRole("heading", { level: 1, name: "Outreach" }),
  ).toHaveCount(1);
  await expect(tabs).toHaveCount(1);
  await expect(tabs).toBeVisible();
  await expect(tabs.getByTestId("map-outreach-tab-needs-you")).toBeVisible();
  await expect(tabs.getByTestId("map-outreach-tab-leads")).toBeVisible();
  await expect(tabs.getByTestId("map-outreach-tab-lists")).toBeVisible();
  await expect(tabs.getByTestId("map-outreach-tab-pipeline")).toBeVisible();
  await expect(tabs.getByTestId("map-outreach-tab-chats")).toBeVisible();
  // Discussion is a plain tab; there is no More menu.
  await expect(tabs.getByTestId("map-outreach-tab-discussion")).toBeVisible();
  await expect(tabs.getByTestId("map-outreach-tab-more")).toHaveCount(0);
  await expect(tabs.getByTestId(`map-outreach-tab-${active}`)).toHaveAttribute(
    "aria-current",
    "page",
  );
  await expectMapWindow(page, 0);
  await expect(page.getByTestId("fullmap-window-peek")).toHaveCount(0);
  await waitForAnimations(page);
  const geometry = await outreachDeskGeometry(page);
  if (expectedGeometry) expect(geometry).toEqual(expectedGeometry);
  return geometry;
}

async function _dispatchPrimaryWorkspaceShortcut(page: Page, digit: string) {
  const cancelled = await page.evaluate((key) => {
    const isMac = /mac|iphone|ipad|ipod/i.test(navigator.platform);
    const event = new KeyboardEvent("keydown", {
      bubbles: true,
      cancelable: true,
      ctrlKey: !isMac,
      key,
      metaKey: isMac,
    });
    const wasNotCancelled = window.dispatchEvent(event);
    return !wasNotCancelled && event.defaultPrevented;
  }, digit);
  expect(cancelled).toBe(true);
}

function _deepGeometry() {
  const box = (selector: string) => {
    const node = document.querySelector<HTMLElement>(selector);
    if (!node) throw new Error(`Missing ${selector}`);
    const bounds = node.getBoundingClientRect();
    return {
      bottom: Math.round(bounds.bottom),
      height: Math.round(bounds.height),
      left: Math.round(bounds.left),
      right: Math.round(bounds.right),
      top: Math.round(bounds.top),
      width: Math.round(bounds.width),
    };
  };
  const stage = document.querySelector<HTMLElement>(
    '[data-testid="cofounder-map-stage"]',
  );
  const window = document.querySelector<HTMLElement>(
    '[data-testid="fullmap-window"]',
  );
  if (!stage || !window) throw new Error("Expected map trail nodes");
  const windowStyle = getComputedStyle(window);
  const stageStyle = getComputedStyle(stage);
  const peekSnapshot = document.querySelector<HTMLElement>(
    ".map-canvas-route-peek-snapshot",
  );
  if (!peekSnapshot) throw new Error("Expected map trail peek snapshot");
  return {
    connector: box(".map-canvas-route-trail-connector"),
    mapTransform: stage.style.getPropertyValue("--company-map-transform"),
    peek: box('[data-testid="fullmap-window-peek"]'),
    peekSnapshotTransform: peekSnapshot.style.transform,
    stageDuration: stageStyle.transitionDuration,
    stageTiming: stageStyle.transitionTimingFunction,
    window: box(".map-canvas-route-window-content"),
    windowDuration: windowStyle.animationDuration,
    windowTiming: windowStyle.animationTimingFunction,
  };
}

type PeekEvidence = {
  paintColours: number;
  peekBounds: string | null;
  sourceAttached: boolean;
  sourceBounds: string | null;
  sourceIntersectsPeek: boolean;
  snapshotPresent: boolean;
};

function boundsLabel(
  bounds: { height: number; width: number; x: number; y: number } | null,
): string | null {
  return bounds
    ? `${Math.round(bounds.x)},${Math.round(bounds.y)} ${Math.round(bounds.width)}x${Math.round(bounds.height)}`
    : null;
}

function paintedColourCount(png: Buffer): number {
  const pngBuffer = png.buffer.slice(
    png.byteOffset,
    png.byteOffset + png.byteLength,
  );
  const decoded = UPNG.decode(pngBuffer);
  const pixels = new Uint8Array(UPNG.toRGBA8(decoded)[0]);
  const colours = new Set<string>();
  for (let index = 0; index < pixels.length; index += 4) {
    if (pixels[index + 3] === 0) continue;
    colours.add(`${pixels[index]},${pixels[index + 1]},${pixels[index + 2]}`);
  }
  return colours.size;
}

function peekInteriorClip(bounds: {
  height: number;
  width: number;
  x: number;
  y: number;
}) {
  const inset = 4;
  return {
    height: Math.max(1, bounds.height - inset * 2),
    width: Math.max(1, bounds.width - inset * 2),
    x: bounds.x + inset,
    y: bounds.y + inset,
  };
}

async function _peekEvidence(
  page: Page,
  sourceTestId: string,
): Promise<PeekEvidence> {
  const peek = page.getByTestId("fullmap-window-peek");
  if ((await peek.count()) === 0) {
    return {
      paintColours: 0,
      peekBounds: null,
      snapshotPresent: false,
      sourceAttached: false,
      sourceBounds: null,
      sourceIntersectsPeek: false,
    };
  }
  const source = peek.getByTestId(sourceTestId);
  const sourceAttached = (await source.count()) > 0;
  const [peekBox, sourceBox, snapshotPresent] = await Promise.all([
    peek.boundingBox(),
    sourceAttached ? source.boundingBox() : null,
    peek.locator(".map-canvas-route-peek-snapshot").count(),
  ]);
  const sourceIntersectsPeek = Boolean(
    peekBox &&
      sourceBox &&
      sourceBox.x + sourceBox.width > peekBox.x &&
      sourceBox.x < peekBox.x + peekBox.width &&
      sourceBox.y + sourceBox.height > peekBox.y &&
      sourceBox.y < peekBox.y + peekBox.height,
  );
  const paintColours = peekBox
    ? paintedColourCount(
        await page.screenshot({
          clip: peekInteriorClip(peekBox),
        }),
      )
    : 0;
  return {
    paintColours,
    peekBounds: boundsLabel(peekBox),
    snapshotPresent: snapshotPresent > 0,
    sourceAttached,
    sourceBounds: boundsLabel(sourceBox),
    sourceIntersectsPeek,
  };
}

test.describe("full map canvas slice 2", () => {
  test.describe.configure({ timeout: 90_000 });

  test("swaps a same-desk tab in place while retaining the starting Sales job", async ({
    page,
  }) => {
    await installFullMap(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await openRoute(page, SALES_PIPELINE);
    await expect(page.getByTestId("outreach-desk-pipeline")).toBeVisible();

    await page.getByTestId("map-outreach-tab-chats").click();
    await expect
      .poll(() => currentRoute(page))
      .toContain("whatsappDeskTab=chats");
    await expect.poll(() => currentRoute(page)).not.toContain("mapJob=");
    await expect(page.getByTestId("map-outreach-tab-chats")).toHaveAttribute(
      "aria-current",
      "page",
    );
    await expectMapWindow(page, 0);
    await expect(page.getByTestId("fullmap-window-peek")).toHaveCount(0);
    await expect(page.locator(".map-shell-trail-part")).toHaveText("Sales");
    await expect(page.locator(".map-shell-trail-job")).toHaveText("Outreach");
  });

  test("swaps Sales tabs and the Leads Find prospects header action in one map window", async ({
    page,
  }) => {
    await installFullMap(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await openRoute(page, SALES_OUTREACH);

    const needsTabs = windowContent(page).getByRole("navigation", {
      name: "Outreach views",
    });
    await needsTabs.getByRole("link", { name: "Lists" }).click();
    await expectRoute(page, "/lists");
    await expectMapWindow(page, 0);
    await expect(page.getByTestId("fullmap-window-peek")).toHaveCount(0);
    await expect(page.getByTestId("fullmap-trail-connector")).toHaveCount(0);

    const listsTabs = windowContent(page).getByRole("navigation", {
      name: "Outreach views",
    });
    await listsTabs.getByRole("link", { name: "Pipeline" }).focus();
    await page.keyboard.press("Enter");
    await expectRoute(
      page,
      `/channels/${MAP_CHANNEL_ID}?whatsappDeskTab=pipeline`,
    );
    await expectMapWindow(page, 0);
    await expect(page.getByTestId("fullmap-window-peek")).toHaveCount(0);
    await expect(page.getByTestId("fullmap-trail-connector")).toHaveCount(0);

    await page.goBack();
    await expectRoute(page, "/lists");
    await expectMapWindow(page, 0);
    await page.goBack();
    await expectRoute(page, SALES_OUTREACH);
    await expectMapWindow(page, 0);

    const returnedNeedsTabs = windowContent(page).getByRole("navigation", {
      name: "Outreach views",
    });
    await returnedNeedsTabs.getByRole("link", { name: "Leads" }).click();
    await expectRoute(page, "/leads");
    await expectMapWindow(page, 0);

    await windowContent(page)
      .getByRole("button", { name: "Find prospects" })
      .click();
    await expectRoute(page, "/discovery");
    await expectMapWindow(page, 0);
    await expect(page.getByTestId("fullmap-window-peek")).toHaveCount(0);
    await expect(page.getByTestId("fullmap-trail-connector")).toHaveCount(0);
  });

  test("keeps every Outreach view in one measured desk from the Sales map job", async ({
    page,
  }) => {
    test.setTimeout(180_000);
    await installFullMap(page, "light", { referenceOutreachBoard: true });

    for (const { height, width } of [
      { height: 1117, width: 1728 },
      { height: 900, width: 1440 },
    ]) {
      await page.setViewportSize({ height, width });
      await page.goto("/#/");
      await expect(page.getByTestId("cofounder-company-map")).toBeVisible();
      await page.getByTestId("cofounder-map-sales").click();
      await page.getByTestId("cofounder-map-job-sales-outreach").click();

      await expectRoute(page, SALES_OUTREACH);
      await expect(page.getByTestId("outreach-desk-needs-you")).toBeVisible();
      const geometry = await expectOutreachDeskFrame(page, "needs-you");

      const tabs = windowContent(page).getByTestId("map-outreach-desk-tabs");
      await tabs.getByTestId("map-outreach-tab-pipeline").click();
      await expectRoute(
        page,
        `/channels/${MAP_CHANNEL_ID}?whatsappDeskTab=pipeline`,
      );
      await expect(page.getByTestId("outreach-desk-pipeline")).toBeVisible();
      await expectOutreachDeskFrame(page, "pipeline", geometry);

      await tabs.getByTestId("map-outreach-tab-chats").click();
      await expectRoute(
        page,
        `/channels/${MAP_CHANNEL_ID}?whatsappDeskTab=chats`,
      );
      await expect(page.getByTestId("whatsapp-outreach")).toBeVisible();
      await expectOutreachDeskFrame(page, "chats", geometry);

      await tabs.getByTestId("map-outreach-tab-leads").click();
      await expectRoute(page, "/leads");
      await expect(page.getByTestId("w10-leads-page")).toBeVisible();
      await expectOutreachDeskFrame(page, "leads", geometry);

      await tabs.getByTestId("map-outreach-tab-lists").click();
      await expectRoute(page, "/lists");
      await expect(page.getByTestId("outreach-lists-page")).toBeVisible();
      await expectOutreachDeskFrame(page, "lists", geometry);

      await windowContent(page)
        .getByRole("link", { name: "Melville guesthouses, Nov" })
        .click();
      await expectRoute(page, `/lists/${FIX1_OUTREACH_LIST_ID}`);
      await expect(page.getByTestId("outreach-list-detail")).toBeVisible();
      await expectOutreachDeskFrame(page, "lists", geometry);

      await tabs.getByTestId("map-outreach-tab-discussion").click();
      await expectRoute(
        page,
        `/channels/${MAP_CHANNEL_ID}?whatsappDeskTab=discussion`,
      );
      await expect(page.getByTestId("channel-drop-zone")).toBeVisible();
      await expectOutreachDeskFrame(page, "discussion", geometry);

      // The retired Knowledge, Canvas and Files views are not addresses any more.
      await page.goto(
        `/#/channels/${MAP_CHANNEL_ID}?whatsappDeskTab=discussion&outreachWorkArea=knowledge`,
      );
      await expect(page.getByTestId("map-outreach-work-area")).toHaveCount(0);
      await expect(page.getByTestId("channel-drop-zone")).toBeVisible();
      await expectOutreachDeskFrame(page, "discussion");

      await page.goBack();
      await expectRoute(
        page,
        `/channels/${MAP_CHANNEL_ID}?whatsappDeskTab=discussion`,
      );
      await expectOutreachDeskFrame(page, "discussion", geometry);

      await page.getByTestId("fullmap-window-close").click();
      await expect(page.getByTestId("fullmap-window")).toHaveCount(0);
      await expect(page.getByTestId("fullmap-window-peek")).toHaveCount(0);
    }
  });

  test("keeps missing WhatsApp setup inside the same Outreach desk", async ({
    page,
  }) => {
    await installFullMap(page, "light", {
      whatsappConnected: false,
      whatsappOutreachChannelId: null,
    });
    await page.setViewportSize({ width: 1728, height: 1117 });
    await page.goto("/#/");
    await page.getByTestId("cofounder-map-sales").click();
    await page.getByTestId("cofounder-map-job-sales-outreach").click();

    await expectRoute(
      page,
      "/leads?mapJob=sales%3AOutreach&outreachDeskTab=needs-you",
    );
    await expect(page.getByTestId("map-outreach-setup")).toBeVisible();
    const geometry = await expectOutreachDeskFrame(page, "needs-you");
    await expect(page.getByTestId("map-outreach-setup")).toContainText(
      "WhatsApp is not connected",
    );

    const tabs = windowContent(page).getByTestId("map-outreach-desk-tabs");
    for (const view of ["pipeline", "chats"] as const) {
      await tabs.getByTestId(`map-outreach-tab-${view}`).click();
      await expectRoute(page, `/leads?outreachDeskTab=${view}`);
      await expect(page.getByTestId("map-outreach-setup")).toBeVisible();
      await expectOutreachDeskFrame(page, view, geometry);
    }

    await tabs.getByTestId("map-outreach-tab-leads").click();
    await expectRoute(page, "/leads");
    await expect(page.getByTestId("w10-leads-page")).toBeVisible();
    await expectOutreachDeskFrame(page, "leads", geometry);

    await tabs.getByTestId("map-outreach-tab-lists").click();
    await expectRoute(page, "/lists");
    await expect(page.getByTestId("outreach-lists-page")).toBeVisible();
    await expectOutreachDeskFrame(page, "lists", geometry);
  });

  test("routes the retired Pipeline path into the map Outreach desk", async ({
    page,
  }) => {
    await installFullMap(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await primeMap(page);
    await page.goto(hashRoute("/pipeline"));

    await expectRoute(
      page,
      `/channels/${MAP_CHANNEL_ID}?whatsappDeskTab=pipeline`,
    );
    await expect(page.getByTestId("outreach-desk-pipeline")).toBeVisible();
    await expect(page.getByTestId("w10-pipeline-page")).toHaveCount(0);
    await expectOutreachDeskFrame(page, "pipeline");
  });

  test("opens a lead from the Outreach desk as a deeper window and closes one level at a time", async ({
    page,
  }) => {
    await installFullMap(page, "light", { referenceOutreachBoard: true });
    await page.setViewportSize({ width: 1440, height: 900 });

    await openSalesLead(page);
    await expect(page.locator(".map-shell-trail-part")).toHaveText("Sales");
    await expect(page.locator(".map-shell-trail-job")).toHaveText("Outreach");

    await page.getByTestId("fullmap-window-close").click();
    await expectMapWindow(page, 0);
    await expect(page.getByTestId("w10-leads-page")).toBeVisible();

    await openSalesLead(page);
    await page.goBack();
    await expectMapWindow(page, 0);
    await page.goForward();
    await expectMapWindow(page, 1);
    await page.reload();
    await expectMapWindow(page, 1);
    await expect(page.getByTestId("fullmap-window-peek")).toBeVisible();

    await page.keyboard.press("Escape");
    await expectMapWindow(page, 0);

    await openSalesLead(page);
    await page.getByRole("button", { name: "Zoom out" }).click();
    await expectMapWindow(page, 0);
  });

  test("Fit closes the complete trail and returns to the whole map", async ({
    page,
  }) => {
    await installFullMap(page, "light", { referenceOutreachBoard: true });
    await page.setViewportSize({ width: 1440, height: 900 });

    await openSalesLead(page);
    await page.getByTestId("cofounder-map-fit").click();
    await expect(page.getByTestId("fullmap-window")).toHaveCount(0);
    await expect(page.getByTestId("cofounder-map-stage")).toBeVisible();
    await expect.poll(() => currentRoute(page)).toBe("/");
  });

  test("keeps one trail when another map job opens", async ({ page }) => {
    await installFullMap(page, "light", { referenceOutreachBoard: true });
    await page.setViewportSize({ width: 1440, height: 900 });

    await openSalesLead(page);
    await page.goto(hashRoute("/discovery?mapJob=sales%3ALead%20finding"));
    await expectMapWindow(page, 0);
    await expect(page.locator(".map-shell-trail-job")).toHaveText(
      "Lead finding",
    );
    await expect(page.getByTestId("fullmap-window-peek")).toHaveCount(0);
  });

  test("captures the FIX1 Sales and Outreach screen audit when requested", async ({
    page,
  }) => {
    test.skip(
      process.env.FIX1_CAPTURE !== "1",
      "capture is requested only for owner-feedback proof",
    );
    test.setTimeout(180_000);
    const screenshotDir =
      process.env.FIX1_SCREENSHOT_DIR ?? "test-results/fix1";
    mkdirSync(screenshotDir, { recursive: true });
    await installFullMap(page, "light", { referenceOutreachBoard: true });
    await installDiscoveryImageMocks(page);
    await page.setViewportSize({ width: 1728, height: 1117 });

    await openSalesOutreach(page);
    await captureFix1Screen(
      page,
      screenshotDir,
      "outreach-needs-you",
      "outreach-desk-needs-you",
      0,
    );

    await openSalesView(page, "Leads", "/leads");
    await captureFix1Screen(
      page,
      screenshotDir,
      "sales-leads",
      "w10-leads-page",
      0,
    );

    await openSalesView(page, "Lists", "/lists");
    await captureFix1Screen(
      page,
      screenshotDir,
      "sales-lists",
      "outreach-lists-page",
      0,
    );

    await windowContent(page)
      .getByRole("link", { name: "Melville guesthouses, Nov" })
      .click();
    await expectRoute(page, `/lists/${FIX1_OUTREACH_LIST_ID}`);
    await captureFix1Screen(
      page,
      screenshotDir,
      "sales-list-melville",
      "outreach-list-detail",
      1,
    );

    await openSalesOutreach(page);
    await openSalesView(
      page,
      "Pipeline",
      `/channels/${MAP_CHANNEL_ID}?whatsappDeskTab=pipeline`,
    );
    await captureFix1Screen(
      page,
      screenshotDir,
      "outreach-pipeline",
      "outreach-desk-pipeline",
      0,
    );

    for (const [view, testId] of [
      ["needs-you", "outreach-desk-needs-you"],
      ["pipeline", "outreach-desk-pipeline"],
      ["chats", "whatsapp-outreach"],
      ["discussion", "channel-drop-zone"],
    ] as const) {
      await openClosingDeskView(page, view);
      await captureFix1Screen(
        page,
        screenshotDir,
        `outreach-${view}`,
        testId,
        0,
      );
    }

    await openSalesOutreach(page);
    await windowContent(page)
      .locator("tr")
      .filter({ hasText: "Jacaranda Lane Guesthouse" })
      .getByRole("link", { name: "Review lead" })
      .click();
    await expectRoute(page, `/sales/lead/${REFERENCE_PROSPECT_IDS.stillroom}`);
    await captureFix1Screen(
      page,
      screenshotDir,
      "sales-lead-jacaranda",
      "w10-prospect-page",
      1,
    );

    await openSalesOutreach(page);
    await windowContent(page)
      .getByRole("button", { name: "Find prospects" })
      .click();
    await expectRoute(page, "/discovery");
    await captureFix1Screen(
      page,
      screenshotDir,
      "sales-discovery",
      "w10-discovery-page",
      0,
    );
  });
});
