import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { expect, type Page } from "@playwright/test";
import { waitForAnimations } from "../helpers/animations";
import { installMockBridge, TEST_IDENTITIES } from "../helpers/bridge";
import { test } from "./cofounder-map-test";
import {
  AYA_PUBKEY,
  MAP_CHANNEL_ID,
  fixture,
  functionHead,
  seedCofounderTheme,
  seedCompanyMapBusiness,
  seedCompanyMapMoneyRails,
  seedCompanyMapWhatsApp,
  selectMapPart,
  workerRun,
} from "./cofounder-map-fixtures";
import {
  COMPANY_MAP_JOBS,
  FUNCTION_DETAILS,
  FUNCTION_ORDER,
} from "../../src/features/cofounder/functions";
import {
  companyMapWindowSearch,
  getCompanyMapJobRoute,
} from "../../src/features/cofounder/companyMapJobRoutes";

type ConnectorState = "live" | "on" | "off";

async function measuredConnector(page: Page, target: string) {
  const connector = page.locator(`[data-map-target="${target}"]`);
  await expect(connector).toHaveCount(1);
  await expect
    .poll(() => connector.evaluate((node) => getComputedStyle(node).stroke))
    .not.toBe("none");
  return connector.evaluate((node) => {
    const style = getComputedStyle(node);
    const tokenColor = (value: string) => {
      const probe = document.createElement("span");
      probe.style.color = value;
      document.body.append(probe);
      const color = getComputedStyle(probe).color;
      probe.remove();
      return color;
    };
    return {
      animationName: style.animationName,
      dashArray: style.strokeDasharray.replaceAll("px", "").replaceAll(" ", ""),
      state: node.getAttribute("data-state"),
      stroke: style.stroke,
      strokeWidth: Number.parseFloat(style.strokeWidth),
      tokens: {
        accent: tokenColor("hsl(var(--colony-accent))"),
        need: tokenColor("hsl(var(--colony-need))"),
        off: tokenColor("hsl(var(--colony-border-strong))"),
        on: tokenColor("hsl(var(--colony-fg-secondary))"),
      },
    };
  });
}

function expectConnectorKind(
  measured: Awaited<ReturnType<typeof measuredConnector>>,
  state: ConnectorState,
) {
  const stroke =
    state === "on"
      ? measured.tokens.on
      : state === "off"
        ? measured.tokens.off
        : measured.tokens.accent;
  expect(measured).toMatchObject({
    dashArray: state === "live" ? "6,7" : state === "on" ? "none" : "2,6",
    state,
    stroke,
    strokeWidth: state === "live" ? 2.5 : 2,
  });
  expect(measured.animationName).toBe(
    state === "live" ? "company-map-dash" : "none",
  );
}

test.describe("co-founder mode desktop", () => {
  test("owner sees the company-only switch and turns it on", async ({
    page,
  }) => {
    await installMockBridge(page, fixture({ enabled: false }));
    await page.goto("/#/settings?section=experimental");

    const toggle = page.getByRole("switch", { name: "Co-founder mode" });
    await expect(toggle).toBeVisible();
    await expect(
      page.getByText(/ only · Owner and admins can switch it/),
    ).toBeVisible();
    await expect(toggle).toHaveAttribute("aria-checked", "false");

    await toggle.click();
    await expect(toggle).toHaveAttribute("aria-checked", "true");
    await page.getByTestId("settings-back-to-app").click();
    await page.getByTestId("sidebar-nav-company-toggle").click();
    await expect(page.getByTestId("sidebar-company-map")).toBeVisible();
  });

  test("a member sees the co-founder switch read-only", async ({ page }) => {
    await installMockBridge(page, fixture({ role: "member", enabled: false }));
    await page.goto("/#/settings?section=experimental");

    const toggle = page.getByRole("switch", { name: "Co-founder mode" });
    await expect(toggle).toBeVisible();
    await expect(toggle).toBeDisabled();
    await expect(toggle).toHaveAttribute("aria-checked", "false");
  });

  test("an owner hires the prebuilt Finance head from the map", async ({
    page,
  }) => {
    await installMockBridge(
      page,
      {
        ...fixture({ includeScout: true, identity: TEST_IDENTITIES.tyler }),
        visualChannels: [
          { id: "22222222-2222-4222-8222-222222222222", name: "general" },
        ],
      },
      { identity: TEST_IDENTITIES.tyler },
    );
    await page.goto("/#/company/map");
    await selectMapPart(page, "finance", "Finance");

    await page.getByTestId("cofounder-hire-head-finance").click();
    const dialog = page.getByTestId("prebuilt-head-hire-dialog");
    await expect(dialog).toContainText("Hire Head of Finance");
    const finish = page.getByTestId("prebuilt-hire-finish");
    await expect(finish).toBeDisabled();
    await expect(finish).toHaveText("Hire Head of Finance");
    await expect(dialog.getByText("Pick all three to hire.")).toBeVisible();
    await expect(page.getByTestId("prebuilt-hire-channel")).toHaveCount(0);

    await page.getByTestId("prebuilt-hire-harness").click();
    await page.getByTestId("prebuilt-hire-harness-option-goose").click();
    const model = page.getByTestId("prebuilt-hire-model");
    await expect(model).toBeEnabled();
    await model.click();
    await page
      .locator("[data-testid^='prebuilt-hire-model-option-']")
      .first()
      .click();
    const effort = page.getByTestId("prebuilt-hire-effort");
    if (await effort.isEnabled()) {
      await effort.click();
      await page
        .locator("[data-testid^='prebuilt-hire-effort-option-']")
        .first()
        .click();
    }
    await expect(finish).toBeEnabled();
    const selectedModel = (await model.getAttribute("data-value")) ?? "";
    expect(selectedModel).not.toBe("");

    await finish.click();
    await expect(dialog).toBeHidden();
    await expect(page.getByTestId("cofounder-map-finance")).toHaveAttribute(
      "data-state",
      "filled",
    );
    await expect(page.getByTestId("cofounder-map-part-card")).toContainText(
      "Head of Finance",
    );
    await expect(page.getByTestId("cofounder-map-part-card")).toContainText(
      "Just hired",
    );
    await expect(page.getByTestId("cofounder-map-part-card")).toContainText(
      "I run Finance from here. To start, send me one invoice you are happy with.",
    );
    await expect(page.getByTestId("cofounder-map-part-card")).not.toContainText(
      "Ask the owner for one invoice they are happy with, to copy its layout and terms.",
    );
    await expect(
      page.getByTestId("cofounder-map-part-card").getByRole("link", {
        name: "Open direct chat",
      }),
    ).toBeVisible();
    const firstMessageOverlapsHub = await page.evaluate(() => {
      const card = document.querySelector(
        "[data-testid='cofounder-map-part-card']",
      );
      const hub = document.querySelector(
        "[data-testid='cofounder-map-company-hub']",
      );
      if (!card || !hub) return true;
      const cardRect = card.getBoundingClientRect();
      const hubRect = hub.getBoundingClientRect();
      return !(
        cardRect.right <= hubRect.left ||
        cardRect.left >= hubRect.right ||
        cardRect.bottom <= hubRect.top ||
        cardRect.top >= hubRect.bottom
      );
    });
    expect(firstMessageOverlapsHub).toBe(false);

    await selectMapPart(page, "brand", "Brand");
    await page.getByTestId("cofounder-hire-head-brand").click();
    await expect(page.getByTestId("prebuilt-hire-harness")).toHaveAttribute(
      "data-value",
      "goose",
    );
    await expect(page.getByTestId("prebuilt-hire-model")).toHaveAttribute(
      "data-value",
      selectedModel,
    );
  });

  test("map hire actions are owner-only and work with keyboard or pointer", async ({
    page,
  }) => {
    await installMockBridge(page, fixture());
    await page.goto("/#/company/map");

    const finance = page.getByTestId("cofounder-map-finance");
    await finance.focus();
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("cofounder-map-part-card")).toContainText(
      "Finance",
    );
    const hire = page.getByTestId("cofounder-hire-head-finance");
    await hire.focus();
    await page.keyboard.press("Enter");
    await expect(page.getByTestId("prebuilt-head-hire-dialog")).toBeVisible();

    await page
      .getByTestId("prebuilt-head-hire-dialog")
      .getByRole("button", { name: "Cancel" })
      .click();
    await expect(page.getByTestId("prebuilt-head-hire-dialog")).toBeHidden();
    await page.getByTestId("cofounder-map-sales").click();
    await expect(page.getByTestId("cofounder-hire-head-sales")).toHaveCount(0);
  });

  test("members cannot see a head hire action", async ({ page }) => {
    await installMockBridge(page, fixture({ role: "member" }));
    await page.goto("/#/company/map");
    await selectMapPart(page, "finance", "Finance");
    await expect(page.getByTestId("cofounder-hire-head-finance")).toHaveCount(
      0,
    );
  });

  test("Team > Hire an agent opens the hire chooser and then the hire form", async ({
    page,
  }) => {
    await installMockBridge(page, fixture({ enabled: false }));
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/#/team");
    await page.getByTestId("team-hire-button").click();
    // Not a bare trip to the map: the chooser of parts is open.
    const chooser = page.getByTestId("hire-chooser-dialog");
    await expect(chooser).toBeVisible();
    await expect(
      chooser.getByRole("heading", { name: "Hire an agent" }),
    ).toBeVisible();
    await expect(chooser.getByTestId("hire-chooser-finance")).toBeEnabled();
    // The request is cleared from the address, so a reload does not open it again.
    await expect(page).toHaveURL(/#\/company\/map$/);
    const directory = process.env.DESIGN_PROOF_DIR;
    if (directory) {
      await waitForAnimations(page);
      await chooser.screenshot({
        path: join(directory, "03-team-hire-chooser.png"),
      });
    }
    await chooser.getByTestId("hire-chooser-finance").click();
    await expect(chooser).toBeHidden();
    await expect(page.getByTestId("prebuilt-head-hire-dialog")).toBeVisible();
    await page
      .getByTestId("prebuilt-head-hire-dialog")
      .getByRole("button", { name: "Cancel" })
      .click();
    await expect(page.getByTestId("prebuilt-head-hire-dialog")).toBeHidden();
    // The map is still the way to hire from a part's own card.
    await selectMapPart(page, "finance", "Finance");
    await expect(page.getByTestId("cofounder-hire-head-finance")).toBeVisible();
  });

  test("Team > Hire an agent also opens the chooser over the map home", async ({
    page,
  }) => {
    await installMockBridge(page, fixture({ enabled: true }));
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/#/team");
    await page.getByTestId("team-hire-button").click();
    await expect(page.getByTestId("hire-chooser-dialog")).toBeVisible();
    await page.getByTestId("hire-chooser-brand").click();
    await expect(page.getByTestId("prebuilt-head-hire-dialog")).toBeVisible();
  });

  test("a member is told only the owner hires", async ({ page }) => {
    await installMockBridge(page, fixture({ role: "member" }));
    await page.goto("/#/company/map?hire=1");
    const chooser = page.getByTestId("hire-chooser-dialog");
    await expect(chooser).toContainText("Only the owner can hire an agent.");
    await expect(chooser.getByTestId("hire-chooser-finance")).toHaveCount(0);
  });

  test("the map card does not cover the company hub at desktop board sizes", async ({
    page,
  }) => {
    await installMockBridge(page, fixture());
    await page.goto("/#/company/map");

    for (const viewport of [
      { width: 1440, height: 900 },
      { width: 1728, height: 1117 },
    ]) {
      await page.setViewportSize(viewport);
      await selectMapPart(page, "finance", "Finance");
      const overlap = await page.evaluate(() => {
        const card = document.querySelector(
          "[data-testid='cofounder-map-part-card']",
        );
        const hub = document.querySelector(
          "[data-testid='cofounder-map-company-hub']",
        );
        if (!card || !hub) return true;
        const cardRect = card.getBoundingClientRect();
        const hubRect = hub.getBoundingClientRect();
        return !(
          cardRect.right <= hubRect.left ||
          hubRect.right <= cardRect.left ||
          cardRect.bottom <= hubRect.top ||
          hubRect.bottom <= cardRect.top
        );
      });
      expect(overlap).toBe(false);
      await page.keyboard.press("Escape");
    }
  });

  test("the company map shows five ordered parts around the company hub", async ({
    page,
  }) => {
    await installMockBridge(page, fixture());
    await seedCompanyMapBusiness(page);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/#/company/map");

    const map = page.getByTestId("cofounder-map-stage");
    await expect(
      page.getByRole("heading", { name: "Company map" }),
    ).toBeVisible();
    await expect(
      page.getByRole("group", { name: /company map$/i }),
    ).toBeVisible();
    await expect(page.getByTestId("cofounder-map-company-hub")).toHaveAttribute(
      "aria-label",
      "Horizon Labs. Lerato Molefe, founder, and Scout, chief of staff. Show the whole company.",
    );
    await expect(map).toHaveAttribute("data-active-part", "none");
    await expect(page.getByTestId("cofounder-map-company-hub")).toBeVisible();
    await expect(page.getByTestId("cofounder-map-desktop")).toBeVisible();
    await expect(page.getByTestId("cofounder-map-phone")).toBeHidden();
    const functions = map.locator("[data-function]");
    await expect(functions).toHaveCount(5);
    await expect
      .poll(() =>
        functions.evaluateAll((nodes) =>
          nodes.map((node) => node.getAttribute("data-function")),
        ),
      )
      .toEqual(["sales", "operations", "customer_success", "finance", "brand"]);
    await expect(map.getByTestId("cofounder-map-sales")).toHaveAttribute(
      "aria-label",
      "Sales, led by Aya",
    );
    await expect(map.getByTestId("cofounder-map-operations")).toHaveAttribute(
      "aria-label",
      "Operations, covered by Scout",
    );
    await expect(map.getByTestId("cofounder-map-sales")).toHaveAttribute(
      "data-state",
      "filled",
    );
    await expect(map.getByTestId("cofounder-map-operations")).toHaveAttribute(
      "data-state",
      "covered_by_scout",
    );
    for (const functionId of ["customer_success", "finance", "brand"]) {
      await expect(
        map.getByTestId(`cofounder-map-${functionId}`),
      ).toHaveAttribute("data-state", "empty");
    }
    const geometry = await map.evaluate((stage) => {
      const stageBounds = stage.getBoundingClientRect();
      const viewport = stage.parentElement as HTMLElement;
      // The canvas fills the window. The board's own controls are still
      // measured against the board, which is what the design numbers are for.
      const viewportBounds = stageBounds;
      const point = (selector: string) => {
        const node = stage.querySelector<HTMLElement>(selector);
        const bounds = node?.getBoundingClientRect();
        return bounds
          ? {
              x: Math.round(bounds.left - stageBounds.left + bounds.width / 2),
              y: Math.round(bounds.top - stageBounds.top + bounds.height / 2),
              width: Math.round(bounds.width),
              height: Math.round(bounds.height),
            }
          : null;
      };
      const viewportMetrics = (selector: string) => {
        const node = viewport.querySelector<HTMLElement>(selector);
        if (!node) return null;
        const bounds = node.getBoundingClientRect();
        const style = getComputedStyle(node);
        return {
          x: Math.round(bounds.left - viewportBounds.left),
          y: Math.round(bounds.top - viewportBounds.top),
          width: Math.round(bounds.width),
          height: Math.round(bounds.height),
          padding: style.padding,
          radius: style.borderRadius,
          right: Math.round(viewportBounds.right - bounds.right),
          bottom: Math.round(viewportBounds.bottom - bounds.bottom),
        };
      };
      const zoomButtons = Array.from(
        viewport.querySelectorAll<HTMLElement>(".company-map-zoom button"),
      ).map((button) => {
        const bounds = button.getBoundingClientRect();
        return {
          width: Math.round(bounds.width),
          height: Math.round(bounds.height),
        };
      });
      const homeCard = stage.querySelector<HTMLElement>(
        '[data-testid="cofounder-map-home-card"]',
      );
      const homeCardBounds = homeCard?.getBoundingClientRect();
      const homeCardStyle = homeCard ? getComputedStyle(homeCard) : null;
      const note = viewport.querySelector<HTMLElement>(".company-map-note");
      const noteBounds = note?.getBoundingClientRect();
      const noteStyle = note ? getComputedStyle(note) : null;
      return {
        size: { width: stageBounds.width, height: stageBounds.height },
        hub: point(
          '[data-testid="cofounder-map-company-hub"] .company-map-hub-disc',
        ),
        parts: Object.fromEntries(
          ["sales", "operations", "customer_success", "finance", "brand"].map(
            (functionId) => [
              functionId,
              point(
                `[data-testid="cofounder-map-${functionId}"] .company-map-part-disc`,
              ),
            ],
          ),
        ),
        zoom: viewportMetrics(".company-map-zoom"),
        zoomButtons,
        homeCard:
          homeCard && homeCardBounds && homeCardStyle
            ? {
                x: Math.round(homeCardBounds.left - stageBounds.left),
                width: Math.round(homeCardBounds.width),
                padding: homeCardStyle.padding,
                radius: homeCardStyle.borderRadius,
                right: Math.round(stageBounds.right - homeCardBounds.right),
                bottom: Math.round(stageBounds.bottom - homeCardBounds.bottom),
              }
            : null,
        note:
          note && noteBounds && noteStyle
            ? {
                text: note.textContent?.trim(),
                fontSize: noteStyle.fontSize,
                right: Math.round(viewportBounds.right - noteBounds.right),
                bottom: Math.round(viewportBounds.bottom - noteBounds.bottom),
              }
            : null,
      };
    });
    expect(geometry).toEqual({
      size: { width: 1400, height: 790 },
      hub: { x: 700, y: 395, width: 120, height: 120 },
      parts: {
        sales: { x: 980, y: 239, width: 88, height: 88 },
        operations: { x: 420, y: 151, width: 88, height: 88 },
        customer_success: { x: 420, y: 387, width: 88, height: 88 },
        finance: { x: 980, y: 562, width: 88, height: 88 },
        brand: { x: 420, y: 623, width: 88, height: 88 },
      },
      zoom: {
        x: 628,
        y: 8,
        width: 140,
        height: 52,
        padding: "4px",
        radius: "14px",
        right: 632,
        bottom: 730,
      },
      zoomButtons: [
        { width: 44, height: 44 },
        { width: 44, height: 44 },
        { width: 44, height: 44 },
      ],
      homeCard: {
        x: 484,
        width: 440,
        padding: "16px",
        radius: "20px",
        right: 476,
        bottom: 6,
      },
      note: {
        text: "Point at a part to see its jobs, or press a part to talk to its head.",
        fontSize: "13px",
        right: 12,
        bottom: 8,
      },
    });
    await expect(page.getByRole("button", { name: "Zoom out" })).toBeVisible();
    await expect(
      page.getByRole("button", { name: "Fit the whole company" }),
    ).toHaveText("Fit");
    await expect(page.getByRole("button", { name: "Zoom in" })).toHaveText("+");
  });

  test("shared Needs you summary drives map part and job badges", async ({
    page,
  }) => {
    await installMockBridge(page, fixture());
    await seedCompanyMapMoneyRails(page);
    await seedCompanyMapWhatsApp(page, MAP_CHANNEL_ID);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/#/company/map");

    await expect(page.getByTestId("cofounder-map-home-card")).toContainText(
      "2 things need your yes.",
    );
    await expect(page.getByTestId("cofounder-map-part-needs-sales")).toHaveText(
      "1",
    );
    await expect(
      page.getByTestId("cofounder-map-part-needs-customer_success"),
    ).toHaveText("1");
    // Calls is gone from the board: its waiting item counts under Outreach.
    await expect(
      page.getByTestId("cofounder-map-job-needs-sales-calls"),
    ).toHaveCount(0);
    await expect(
      page.getByTestId("cofounder-map-job-needs-sales-outreach"),
    ).toHaveText("1");
  });

  test("current connectors follow the board runner states, not needs badges", async ({
    page,
  }) => {
    await installMockBridge(page, fixture());
    await seedCompanyMapMoneyRails(page);
    await seedCompanyMapWhatsApp(page, MAP_CHANNEL_ID);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/#/company/map");

    await expect(
      page.getByTestId("cofounder-map-part-needs-customer_success"),
    ).toHaveText("1");
    expectConnectorKind(await measuredConnector(page, "sales"), "on");
    const waitingCustomerSuccess = await measuredConnector(
      page,
      "customer_success",
    );
    expectConnectorKind(waitingCustomerSuccess, "off");
    expect(waitingCustomerSuccess.stroke).not.toBe(
      waitingCustomerSuccess.tokens.need,
    );

    await selectMapPart(page, "sales", "Sales");
    const quotes = await measuredConnector(page, "sales:Lead finding");
    expectConnectorKind(quotes, "on");
    expect(quotes.stroke).not.toBe(quotes.tokens.need);
    await expect(page.locator('[data-map-target="sales:Calls"]')).toHaveCount(
      0,
    );

    // The other four parts have no jobs, so opening one draws no job wires.
    for (const functionId of [
      "finance",
      "customer_success",
      "brand",
    ] as const) {
      await selectMapPart(page, functionId, FUNCTION_DETAILS[functionId].name);
      await expect(
        page.locator(`[data-map-target^="${functionId}:"]`),
      ).toHaveCount(0);
    }
    await expect(
      page.locator('[data-map-connector][data-state="seat"]'),
    ).toHaveCount(0);
  });

  test("a running part uses live wires for its waiting jobs", async ({
    page,
  }) => {
    const pageErrors: string[] = [];
    page.on("pageerror", (error) => pageErrors.push(error.message));
    await installMockBridge(
      page,
      fixture({ workerRuns: [workerRun({ status: "running" })] }),
    );
    await seedCompanyMapMoneyRails(page);
    await seedCompanyMapWhatsApp(page, MAP_CHANNEL_ID);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/#/company/map");

    await page.waitForTimeout(250);
    expect(pageErrors).toEqual([]);
    await expect(page.getByTestId("cofounder-map-stage")).toBeVisible();
    await expect(page.locator('[data-map-target="sales"]')).toHaveAttribute(
      "data-state",
      "live",
    );
    expectConnectorKind(await measuredConnector(page, "sales"), "live");

    await selectMapPart(page, "sales", "Sales");
    // A running part keeps its jobs wired as the head's, never as seats.
    expectConnectorKind(
      await measuredConnector(page, "sales:Lead finding"),
      "on",
    );
  });

  test("map-home bar follows the open part and closes its arm", async ({
    page,
  }) => {
    await installMockBridge(page, fixture(), {
      previewFeatureOverrides: { map_home: true },
    });
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/#/");

    const stage = page.getByTestId("cofounder-map-stage");
    await expect(page.getByTestId("map-shell-company")).toBeVisible();
    await page.getByTestId("cofounder-map-sales").click();
    await expect(stage).toHaveAttribute("data-active-part", "sales");
    await expect(page.getByTestId("map-shell-map-button")).toBeVisible();
    await expect(page.getByTestId("map-shell-trail")).toHaveText(
      "Sales/All of Sales",
    );
    await expect(page.getByTestId("map-shell-company")).toHaveCount(0);
    expect(new URL(page.url()).hash).toBe("#/");

    await page.getByTestId("map-shell-map-button").click();
    await expect(stage).toHaveAttribute("data-active-part", "none");
    await expect(page.getByTestId("map-shell-company")).toBeVisible();
    await expect(page.getByTestId("map-shell-map-button")).toHaveCount(0);
    await expect(page.getByTestId("map-shell-trail")).toHaveCount(0);
    expect(new URL(page.url()).hash).toBe("#/");
  });

  test("the canvas fills the window under the bar and the board sits in its middle", async ({
    page,
  }) => {
    // Owner report, 13 Nov: on a tall window the dotted canvas stopped at the
    // board's 790px and a blank band showed below it.
    await installMockBridge(page, fixture(), {
      previewFeatureOverrides: { map_home: true },
    });
    const measure = () =>
      page.evaluate(() => {
        const box = (selector: string) => {
          const bounds = document
            .querySelector(selector)
            ?.getBoundingClientRect();
          return bounds
            ? {
                left: Math.round(bounds.left),
                top: Math.round(bounds.top),
                right: Math.round(bounds.right),
                bottom: Math.round(bounds.bottom),
              }
            : null;
        };
        const scroll = document.querySelector(".company-map-scroll");
        return {
          window: { width: window.innerWidth, height: window.innerHeight },
          bar: box('[data-testid="map-shell-bar"]'),
          canvas: box(".company-map-scroll"),
          dotted: scroll
            ? getComputedStyle(scroll).backgroundImage.includes("gradient")
            : false,
          board: box(".company-map-stage"),
          zoom: box(".company-map-zoom"),
          note: box(".company-map-note"),
          scrollWidth: scroll?.scrollWidth ?? 0,
        };
      });

    await page.setViewportSize({ width: 2000, height: 1228 });
    await page.goto("/#/");
    await expect(page.getByTestId("cofounder-map-stage")).toBeVisible();
    const tall = await measure();
    expect(tall.dotted).toBe(true);
    // The canvas runs from the bar to the bottom and across the full width.
    expect(tall.canvas).toEqual({
      left: 0,
      top: tall.bar?.bottom,
      right: 2000,
      bottom: 1228,
    });
    // The 1400 by 790 board is centred in it.
    expect(tall.board).toMatchObject({ left: 300, right: 1700 });
    const above = (tall.board?.top ?? 0) - (tall.canvas?.top ?? 0);
    const below = (tall.canvas?.bottom ?? 0) - (tall.board?.bottom ?? 0);
    expect(Math.abs(above - below)).toBeLessThanOrEqual(8);
    // Zoom stays at the top middle of the canvas, the hint in its corner.
    expect((tall.zoom?.top ?? 0) - (tall.canvas?.top ?? 0)).toBe(28);
    expect(((tall.zoom?.left ?? 0) + (tall.zoom?.right ?? 0)) / 2).toBeCloseTo(
      998,
      0,
    );
    expect(2000 - (tall.note?.right ?? 0)).toBe(32);
    expect(1228 - (tall.note?.bottom ?? 0)).toBe(34);

    // At the design's own window size nothing moved: the board starts 20px
    // under the bar and 20px from the left.
    await page.setViewportSize({ width: 1440, height: 900 });
    const design = await measure();
    expect(design.canvas?.bottom).toBe(900);
    expect(design.board).toMatchObject({
      left: 20,
      top: (design.bar?.bottom ?? 0) + 20,
    });

    // A window narrower than the board scrolls sideways instead of cutting it.
    await page.setViewportSize({ width: 1100, height: 700 });
    const narrow = await measure();
    expect(narrow.scrollWidth).toBe(1400);
  });

  test("Sales reveals its jobs and closes with Escape; the other parts have none", async ({
    page,
  }) => {
    await installMockBridge(page, fixture());
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/#/company/map");

    const cases = [
      ["sales", "Sales", 2],
      ["operations", "Operations", 0],
      ["customer_success", "Customer Success", 0],
      ["finance", "Finance", 0],
      ["brand", "Brand", 0],
    ] as const;
    for (const [functionId, name, jobCount] of cases) {
      await selectMapPart(page, functionId, name);
      await expect(page.getByTestId("cofounder-map-stage")).toHaveAttribute(
        "data-active-part",
        functionId,
      );
      await expect(
        page.locator(`[data-map-group="${functionId}"][data-job]`),
      ).toHaveCount(jobCount);
      await expect(
        page.getByTestId(`cofounder-map-${functionId}`),
      ).toHaveAttribute("aria-expanded", "true");
      if (functionId === "operations") {
        await expect(page.getByTestId("cofounder-map-part-card")).toContainText(
          "Scout runs Operations for now.",
        );
      }
      await page.keyboard.press("Escape");
      await expect(page.getByTestId("cofounder-map-stage")).toHaveAttribute(
        "data-active-part",
        "none",
      );
    }
  });

  test("the open Sales arm and card match the measured board", async ({
    page,
  }) => {
    await installMockBridge(page, fixture());
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/#/company/map");
    await selectMapPart(page, "sales", "Sales");

    const stage = page.getByTestId("cofounder-map-stage");
    await expect(stage).toHaveAttribute("data-active-part", "sales");
    await expect(page.getByTestId("cofounder-map-part-card")).toContainText(
      "Find small businesses that need a better website, start the conversation and close.",
    );
    await expect(page.getByTestId("cofounder-map-part-card")).toContainText(
      "Aya runs Sales.",
    );
    await expect(page.getByTestId("cofounder-map-part-card")).toContainText(
      "Part of your company",
    );
    // The Sales page is gone: the card offers no link into it.
    await expect(
      page.getByRole("link", { name: "Open Sales", exact: true }),
    ).toHaveCount(0);
    await expect(
      page.getByTestId("cofounder-map-part-card").getByRole("button", {
        name: "Close",
      }),
    ).toBeVisible();

    const measured = await stage.evaluate((node) => {
      const stageBounds = node.getBoundingClientRect();
      const bounds = (selector: string) => {
        const element = node.querySelector<HTMLElement>(selector);
        const rect = element?.getBoundingClientRect();
        if (!rect) return null;
        const style = getComputedStyle(element);
        return {
          x: Math.round(rect.left - stageBounds.left),
          y: Math.round(rect.top - stageBounds.top),
          width: Math.round(rect.width),
          height: Math.round(rect.height),
          padding: style.padding,
          radius: style.borderRadius,
          background: style.backgroundColor,
          right: Math.round(stageBounds.right - rect.right),
          bottom: Math.round(stageBounds.bottom - rect.bottom),
        };
      };
      return {
        card: bounds('[data-testid="cofounder-map-part-card"]'),
        salesCircle: bounds(
          '[data-testid="cofounder-map-sales"] .company-map-part-disc',
        ),
        firstJob: bounds(
          '[data-testid="cofounder-map-job-sales-lead-finding"]',
        ),
        firstJobCircle: bounds(
          '[data-testid="cofounder-map-job-sales-lead-finding"] .company-map-job-disc',
        ),
        highlight: bounds(".company-map-highlight"),
        closeAction: bounds('[data-testid="cofounder-map-part-card"] button'),
      };
    });
    expect(measured.card).toMatchObject({
      x: 484,
      width: 440,
      padding: "16px",
      radius: "20px",
      right: 476,
      bottom: 6,
    });
    expect(measured.salesCircle).toMatchObject({
      x: 936,
      y: 195,
      width: 88,
      height: 88,
    });
    expect(measured.firstJob).toMatchObject({
      x: 1156,
      y: 188,
      width: 232,
      height: 48,
    });
    expect(measured.firstJobCircle).toMatchObject({ width: 48, height: 48 });
    expect(measured.highlight).toMatchObject({
      x: 930,
      y: 189,
      width: 100,
      height: 100,
    });
    expect(measured.closeAction).toMatchObject({
      height: 44,
      background: "rgb(243, 239, 244)",
    });
  });

  test("an empty part keeps its dashed circle and plus", async ({ page }) => {
    await installMockBridge(page, fixture());
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/#/company/map");

    const finance = page.getByTestId("cofounder-map-finance");
    await expect(finance).toHaveAttribute("data-state", "empty");
    const circle = finance.locator(".company-map-part-disc");
    const measured = await circle.evaluate((node) => {
      const style = getComputedStyle(node);
      const bounds = node.getBoundingClientRect();
      const plus = node.querySelector("svg")?.getBoundingClientRect();
      return {
        width: bounds.width,
        height: bounds.height,
        borderStyle: style.borderTopStyle,
        plusWidth: plus?.width,
        plusHeight: plus?.height,
      };
    });
    expect(measured).toEqual({
      width: 88,
      height: 88,
      borderStyle: "dashed",
      plusWidth: 24,
      plusHeight: 24,
    });
  });

  test("hover, focus, Close, and the blank board control the active part", async ({
    page,
  }) => {
    await installMockBridge(page, fixture(), {
      previewFeatureOverrides: { map_home: true },
    });
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/#/");

    const stage = page.getByTestId("cofounder-map-stage");
    const sales = page.getByTestId("cofounder-map-sales");
    await sales.hover();
    await expect(stage).toHaveAttribute("data-active-part", "sales");
    await expect(page.getByTestId("map-shell-trail")).toHaveText(
      "Sales/All of Sales",
    );
    await expect(page.getByTestId("cofounder-map-operations")).toHaveAttribute(
      "data-faded",
      "true",
    );

    // Pointing at or focusing a part with no jobs opens nothing.
    const brand = page.getByTestId("cofounder-map-brand");
    await brand.hover();
    await brand.focus();
    await expect(stage).toHaveAttribute("data-active-part", "sales");
    await page.keyboard.press("Escape");
    await expect(stage).toHaveAttribute("data-active-part", "none");
    await brand.focus();
    await expect(stage).toHaveAttribute("data-active-part", "none");
    await expect(page.getByTestId("map-shell-company")).toBeVisible();

    await selectMapPart(page, "finance", "Finance");
    await page
      .getByTestId("cofounder-map-part-card")
      .getByRole("button", { name: "Close" })
      .click();
    await expect(stage).toHaveAttribute("data-active-part", "none");

    await selectMapPart(page, "sales", "Sales");
    await stage.click({ position: { x: 30, y: 30 } });
    await expect(stage).toHaveAttribute("data-active-part", "none");

    await page.getByRole("button", { name: "Zoom in" }).click();
    await page.getByRole("button", { name: "Zoom in" }).click();
    await expect(page.getByTestId("cofounder-map-zoom-level")).toHaveText(
      "130 percent",
    );
    const viewport = page.locator(".company-map-viewport");
    const bounds = await viewport.boundingBox();
    expect(bounds).not.toBeNull();
    await page.mouse.move((bounds?.x ?? 0) + 100, (bounds?.y ?? 0) + 100);
    await page.mouse.down();
    await page.mouse.move((bounds?.x ?? 0) + 140, (bounds?.y ?? 0) + 130);
    await page.mouse.up();
    await expect(stage).toHaveCSS(
      "transform",
      "matrix(1.3, 0, 0, 1.3, 40, 30)",
    );
    await page.getByTestId("cofounder-map-fit").click();
    await expect(page.getByTestId("cofounder-map-zoom-level")).toHaveText(
      "100 percent",
    );
  });

  test("every map-home job link follows its route table entry", async ({
    page,
  }) => {
    await installMockBridge(page, fixture(), {
      previewFeatureOverrides: { map_home: true },
    });
    await seedCompanyMapWhatsApp(page, MAP_CHANNEL_ID);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/#/");
    await expect(page.getByTestId("map-shell-bar")).toBeVisible();
    await selectMapPart(page, "sales", "Sales");
    for (const jobName of COMPANY_MAP_JOBS.sales) {
      const route = getCompanyMapJobRoute("sales", jobName);
      if (!route) throw new Error(`${jobName} has no route`);
      const path =
        route.kind === "app"
          ? route.to
          : `/channels/${MAP_CHANNEL_ID}?whatsappDeskTab=${route.tab}`;
      const jobId = jobName.toLowerCase().replaceAll(" ", "-");
      const href = await page
        .getByTestId(`cofounder-map-job-sales-${jobId}`)
        .getAttribute("href");
      const target = href?.split("#")[1] ?? "";
      const [targetPath, targetSearch] = target.split("?", 2);
      expect(targetPath).toBe(path.split("?", 1)[0]);
      const params = new URLSearchParams(targetSearch ?? path.split("?", 2)[1]);
      expect(params.get("whatsappDeskTab")).toBe(
        route.kind === "whatsapp" ? route.tab : null,
      );
      expect(params.get("mapJob")).toBe(
        companyMapWindowSearch("sales", jobName)?.mapJob ?? null,
      );
    }
    // No other part has a job to link to.
    for (const functionId of FUNCTION_ORDER.filter((id) => id !== "sales")) {
      await page.keyboard.press("Escape");
      await selectMapPart(page, functionId, FUNCTION_DETAILS[functionId].name);
      await expect(
        page.locator(`[data-map-group="${functionId}"][data-job]`),
      ).toHaveCount(0);
    }
  });

  test("Finance sends a new hire to the named prebuilt head", async ({
    page,
  }) => {
    await installMockBridge(page, fixture());
    await page.goto("/#/company/map");

    await selectMapPart(page, "finance", "Finance");
    await expect(page.getByTestId("cofounder-hire-head-finance")).toHaveText(
      "Hire Head of Finance",
    );
    await expect(page.getByRole("link", { name: /Bookkeeper/ })).toHaveCount(0);
  });

  test("a Scout-covered part still offers its named head", async ({ page }) => {
    await installMockBridge(page, fixture());
    await page.goto("/#/company/map");

    await selectMapPart(page, "operations", "Operations");
    await expect(page.getByTestId("cofounder-hire-head-operations")).toHaveText(
      "Hire Head of Operations",
    );
    await expect(page.getByTestId("cofounder-map-part-card")).toContainText(
      "Scout runs Operations for now.",
    );
  });

  test("a slot whose lead left the team is displayed as empty", async ({
    page,
  }) => {
    await installMockBridge(
      page,
      fixture({
        includeAya: false,
        functionHeads: [functionHead("sales", "filled", AYA_PUBKEY)],
      }),
    );
    await page.goto("/#/company/map");

    await expect(page.getByTestId("cofounder-map-sales")).toHaveAttribute(
      "data-state",
      "empty",
    );
    await expect(page.getByTestId("cofounder-map-sales")).toHaveAttribute(
      "aria-label",
      "Sales, empty slot",
    );
  });

  test("the phone stack fits 390px and keeps every control reachable", async ({
    page,
  }) => {
    await installMockBridge(page, fixture());
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/#/company/map");
    const phone = page.getByTestId("cofounder-map-phone");
    await expect(phone).toBeVisible();
    await expect(page.getByTestId("cofounder-map-desktop")).toBeHidden();
    for (const functionId of FUNCTION_ORDER) {
      await phone.getByTestId(`cofounder-map-phone-${functionId}`).click();
      const controls = phone.locator("button:visible, a:visible");
      for (let index = 0; index < (await controls.count()); index += 1) {
        const control = controls.nth(index);
        await control.scrollIntoViewIfNeeded();
        const box = await control.boundingBox();
        expect(box?.height).toBeGreaterThanOrEqual(44);
        expect(box?.x).toBeGreaterThanOrEqual(0);
        expect((box?.x ?? 0) + (box?.width ?? 0)).toBeLessThanOrEqual(390);
      }
      expect(
        await page.evaluate(
          () =>
            document.documentElement.scrollWidth -
            document.documentElement.clientWidth,
        ),
      ).toBe(0);
    }
  });

  for (const theme of ["light", "dark"] as const) {
    test(`captures every company map state at 1440 and 390 in ${theme}`, async ({
      page,
    }) => {
      test.setTimeout(120_000);
      const screenshotDir = "test-results/cofounder-map-board";
      mkdirSync(screenshotDir, { recursive: true });
      const desktopStates = [
        { name: "no-part-open" },
        { name: "sales-open", functionId: "sales", label: "Sales" },
        {
          name: "operations-open",
          functionId: "operations",
          label: "Operations",
        },
        {
          name: "customer-success-open",
          functionId: "customer_success",
          label: "Customer Success",
        },
        { name: "finance-open", functionId: "finance", label: "Finance" },
        { name: "brand-open", functionId: "brand", label: "Brand" },
        { name: "zoomed", zoom: true },
      ] as const;

      const capturePage = page;
      await seedCofounderTheme(capturePage, theme);
      await installMockBridge(capturePage, fixture({ includeScout: true }), {
        previewFeatureOverrides: { map_home: true },
      });
      await seedCompanyMapBusiness(capturePage);
      await seedCompanyMapMoneyRails(capturePage);
      await seedCompanyMapWhatsApp(capturePage, MAP_CHANNEL_ID);
      await capturePage.emulateMedia({ colorScheme: theme });
      await capturePage.setViewportSize({ width: 1440, height: 900 });
      await capturePage.goto("/#/");
      await expect(capturePage.getByTestId("map-shell-bar")).toBeVisible();
      await expect(
        capturePage.getByTestId("cofounder-map-stage"),
      ).toBeVisible();
      await expect(
        capturePage.getByTestId("cofounder-map-company-logo"),
      ).toHaveAttribute("data-source", "profile");
      await expect(
        capturePage.getByRole("heading", { name: "Company map" }),
      ).toBeVisible();
      await expect(
        capturePage.getByTestId("cofounder-map-home-card"),
      ).toContainText("2 things need your yes.");
      await expect
        .poll(() =>
          capturePage.evaluate(() =>
            document.documentElement.classList.contains("dark"),
          ),
        )
        .toBe(theme === "dark");

      for (const state of desktopStates) {
        await capturePage.getByTestId("cofounder-map-fit").click();
        if ("functionId" in state) {
          await selectMapPart(capturePage, state.functionId, state.label);
        }
        if ("zoom" in state && state.zoom) {
          await capturePage.getByRole("button", { name: "Zoom in" }).click();
          await capturePage.getByRole("button", { name: "Zoom in" }).click();
        }
        await waitForAnimations(capturePage);
        await capturePage.screenshot({
          animations: "disabled",
          fullPage: false,
          path: join(screenshotDir, `${state.name}-${theme}-1440.png`),
        });
        if ("functionId" in state) {
          await capturePage.keyboard.press("Escape");
          await expect(
            capturePage.getByTestId("cofounder-map-stage"),
          ).toHaveAttribute("data-active-part", "none");
        }
      }

      await capturePage.setViewportSize({ width: 390, height: 844 });
      await expect(
        capturePage.getByTestId("cofounder-map-desktop"),
      ).toBeHidden();
      await expect(
        capturePage.getByTestId("cofounder-map-phone"),
      ).toBeVisible();
      await waitForAnimations(capturePage);
      await capturePage.screenshot({
        animations: "disabled",
        fullPage: false,
        path: join(screenshotDir, `phone-no-part-open-${theme}-390.png`),
      });
      await capturePage.getByTestId("cofounder-map-phone-sales").click();
      await expect(
        capturePage.getByTestId("cofounder-map-phone-sales"),
      ).toHaveAttribute("aria-expanded", "true");
      await expect(
        capturePage.getByTestId("cofounder-map-phone-job-sales-lead-finding"),
      ).toBeVisible();
      await waitForAnimations(capturePage);
      await capturePage.screenshot({
        animations: "disabled",
        fullPage: false,
        path: join(screenshotDir, `phone-sales-open-${theme}-390.png`),
      });
    });
  }
});
