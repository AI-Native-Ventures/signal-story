import { expect, test } from "@playwright/test";
import type { Page } from "@playwright/test";

import { installMockBridge } from "../helpers/bridge";
import {
  AYA_PUBKEY,
  SCOUT_PUBKEY,
  fixture,
  functionHead,
} from "./cofounder-map-fixtures";
import {
  REFERENCE_AGENTS,
  REFERENCE_CHANNEL_IDS,
} from "../../src/testing/e2eReferenceWorkspace";
import { OWNER_PUBKEY, prepareMapShell } from "./mapShellTestSupport";

/**
 * "Strip Colony to its core", stage 1: the cut screens are unhooked. Their
 * addresses go to the map home, nothing in the shell links to them, the four
 * parts that are people open their head's chat, and Settings holds the Access
 * list that used to have a page of its own.
 */

const MAP_HOME_FLAG = { previewFeatureOverrides: { map_home: true } };

/** Every address the cut screens had. Each lands on the map home. */
const CUT_ROUTES = [
  "/company/weekly-review",
  "/today",
  "/today/reviews-empty",
  "/navigation/start",
  "/navigation/history",
  "/power",
  "/money",
  "/money/invoices",
  "/money/invoice/3e3a7000-0000-4000-8000-000000000027",
  "/money/revenue",
  "/money/revenue/3e3a7000-0000-4000-8000-000000000027",
  "/company/function/operations",
  "/company/function/finance",
  "/company/function/sales",
  "/hire/roles",
  "/hire/role-pack",
  "/company/access",
  "/activity",
  "/work",
  "/work/3e3a7000-0000-4000-8000-000000000031",
] as const;

/** The screens' own roots. None may ever be drawn, not even for a frame. */
const CUT_SCREEN_TEST_IDS = [
  "today-screen",
  "power-screen",
  "cofounder-function-screen",
  "cofounder-weekly-review",
  "cofounder-weekly-review-card",
  "hire-roles",
  "hire-role-pack-editor",
  "home-inbox",
] as const;

async function watchForCutScreens(page: Page) {
  await page.addInitScript((testIds) => {
    const seen = new Set<string>();
    (window as unknown as { __cutScreensSeen: Set<string> }).__cutScreensSeen =
      seen;
    const selector = testIds.map((id) => `[data-testid="${id}"]`).join(",");
    const scan = (root: ParentNode) => {
      for (const node of root.querySelectorAll(selector)) {
        seen.add(node.getAttribute("data-testid") ?? "");
      }
    };
    new MutationObserver(() => scan(document)).observe(document, {
      childList: true,
      subtree: true,
    });
  }, CUT_SCREEN_TEST_IDS);
}

async function cutScreensSeen(page: Page): Promise<string[]> {
  return page.evaluate(() => [
    ...((window as unknown as { __cutScreensSeen?: Set<string> })
      .__cutScreensSeen ?? []),
  ]);
}

/** The people fixture, for tests that only need Aya and Scout on the team. */
function peopleFixtureForAgents() {
  return fixture({ includeScout: true });
}

function hashPath(page: Page): string {
  return new URL(page.url()).hash.replace(/^#/, "").split("?")[0];
}

test.describe("cut routes", () => {
  test("every cut address redirects to the map home and never draws the old screen", async ({
    page,
  }) => {
    await watchForCutScreens(page);
    await prepareMapShell(page, {
      theme: "light",
      width: 1440,
      height: 900,
      featureEnabled: true,
    });

    // The control: a kept address does not redirect.
    await page.goto("/#/today/needs-you");
    await expect(page.getByTestId("cofounder-needs-you-screen")).toBeVisible();
    expect(hashPath(page)).toBe("/today/needs-you");

    for (const route of CUT_ROUTES) {
      await page.goto("/#/team");
      await expect(page.getByTestId("map-shell-trail")).toHaveText("Team");
      await page.goto(`/#${route}`);
      await expect.poll(() => hashPath(page), { message: route }).toBe("/");
      await expect(page.getByTestId("cofounder-company-map")).toBeVisible();
    }
    expect(await cutScreensSeen(page)).toEqual([]);
  });

  test("a cut address leaves no dead entry behind: Back skips it", async ({
    page,
  }) => {
    await prepareMapShell(page, {
      theme: "light",
      width: 1440,
      height: 900,
      featureEnabled: true,
    });
    await page.goto("/#/team");
    await expect(page.getByTestId("map-shell-trail")).toHaveText("Team");
    await page.goto("/#/money");
    await expect.poll(() => hashPath(page)).toBe("/");
    await page.goBack();
    await expect.poll(() => hashPath(page)).toBe("/team");
  });

  test("the cut addresses also redirect in the classic layout", async ({
    page,
  }) => {
    await watchForCutScreens(page);
    await installMockBridge(page, fixture());
    await page.goto("/#/");
    await expect(page.getByTestId("app-sidebar")).toBeVisible();
    for (const route of [
      "/today",
      "/power",
      "/money",
      "/work",
      "/company/access",
    ]) {
      await page.goto("/#/team");
      await page.goto(`/#${route}`);
      await expect.poll(() => hashPath(page), { message: route }).toBe("/");
    }
    const seen = await cutScreensSeen(page);
    // The classic home is the activity feed, so its own root is allowed here.
    expect(seen.filter((id) => id !== "home-inbox")).toEqual([]);
  });
});

test.describe("no way into a cut screen from the shell", () => {
  test("the top bar, the profile menu and the phone menu offer none", async ({
    page,
  }) => {
    await prepareMapShell(page, {
      theme: "light",
      width: 1440,
      height: 900,
      featureEnabled: true,
    });
    const bar = page.getByTestId("map-shell-bar");
    await expect(bar).toBeVisible();

    // Nothing in the bar links to a cut address.
    const barHrefs = await bar
      .locator("a[href]")
      .evaluateAll((links) => links.map((link) => link.getAttribute("href")));
    for (const href of barHrefs) {
      expect(href ?? "").not.toMatch(
        /#\/(activity|power|money|work|today(?!\/needs-you)|company\/(access|function|weekly-review)|hire\/roles)/,
      );
    }
    for (const label of ["Activity", "Power", "Money", "Work"]) {
      await expect(
        bar.getByRole("button", { name: label, exact: true }),
      ).toHaveCount(0);
      await expect(
        bar.getByRole("link", { name: label, exact: true }),
      ).toHaveCount(0);
    }

    // The bell is gone from the top bar; the Needs you button opens Needs you.
    await expect(page.getByTestId("map-shell-bell")).toHaveCount(0);
    await expect(
      bar.getByRole("button", { name: "Open Needs you", exact: true }),
    ).toHaveCount(0);
    await page
      .locator(".map-shell-desktop-actions")
      .getByTestId("map-shell-needs-you")
      .click();
    await expect.poll(() => hashPath(page)).toBe("/today/needs-you");

    await page.goto("/#/team");
    await page.getByTestId("map-shell-avatar").click();
    const menu = page.getByTestId("profile-popover");
    await expect(menu).toBeVisible();
    await expect(menu.getByTestId("map-shell-power")).toHaveCount(0);
    await expect(menu.getByText("Power", { exact: true })).toHaveCount(0);
    await expect(menu.getByText("AI spend", { exact: false })).toHaveCount(0);
    await expect(menu.getByText("Money", { exact: false })).toHaveCount(0);
    await expect(menu.getByTestId("map-shell-signout")).toBeVisible();
    await page.keyboard.press("Escape");
  });

  test("the phone menu has no Activity entry", async ({ page }) => {
    await prepareMapShell(page, {
      theme: "light",
      width: 390,
      height: 844,
      featureEnabled: true,
    });
    await page.getByTestId("map-shell-mobile-menu-button").click();
    const sheet = page.getByTestId("map-shell-mobile-sheet");
    await expect(sheet).toBeVisible();
    await expect(
      sheet.getByRole("button", { name: "Customers" }),
    ).toBeVisible();
    await expect(sheet.getByRole("button", { name: "Activity" })).toHaveCount(
      0,
    );
    await sheet.getByTestId("map-shell-avatar").click();
    await expect(page.getByTestId("map-shell-power")).toHaveCount(0);
  });

  test("search offers no cut screen, even when asked by its name", async ({
    page,
  }) => {
    await prepareMapShell(page, {
      theme: "light",
      width: 1440,
      height: 900,
      featureEnabled: true,
    });
    await page.getByTestId("open-search").click();
    const results = page.getByTestId("search-results");
    await expect(results).toBeVisible();
    const cutNames =
      /^(Activity|Power|AI spend|Money|Invoices|Revenue|Work|Weekly review|Role catalog|Today)\b/i;
    for (const query of ["", "Money", "Power", "Activity", "Weekly review"]) {
      if (query) await page.getByTestId("search-dialog-input").fill(query);
      const entries = await results
        .locator("button, a[href]")
        .evaluateAll((nodes) =>
          nodes.map((node) => ({
            href: node.getAttribute("href") ?? "",
            text: (node.textContent ?? "").trim(),
          })),
        );
      for (const entry of entries) {
        expect(entry.text).not.toMatch(cutNames);
        expect(entry.href).not.toMatch(
          /#\/(activity|power|money|work|today(?!\/needs-you)|company\/(access|function|weekly-review)|hire\/roles)/,
        );
      }
    }
  });
});

test.describe("parts that are people", () => {
  /** Finance and Operations have a head; Customer Success has none. */
  function peopleFixture(extra: Record<string, unknown> = {}) {
    return {
      ...fixture({
        includeScout: true,
        functionHeads: [
          functionHead("sales", "filled", AYA_PUBKEY),
          functionHead("finance", "filled", AYA_PUBKEY),
          functionHead("operations", "filled", SCOUT_PUBKEY),
          functionHead("brand", "covered_by_scout"),
        ],
      }),
      ...extra,
    };
  }

  async function openBoard(page: Page, extra?: Record<string, unknown>) {
    await installMockBridge(page, peopleFixture(extra), MAP_HOME_FLAG);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/#/");
    await expect(page.getByTestId("cofounder-map-stage")).toBeVisible();
  }

  test("pressing a part with a head opens the chat with that head", async ({
    page,
  }) => {
    await openBoard(page);
    // The mock names a direct chat after the two people in it.
    for (const [functionId, headName] of [
      ["finance", /alice/],
      ["operations", /bob/],
    ] as const) {
      await page.goto("/#/");
      await page.getByTestId(`cofounder-map-${functionId}`).click();
      await expect
        .poll(() => hashPath(page), { message: functionId })
        .toMatch(/^\/channels\//);
      await expect(page.getByTestId("chat-title")).toHaveText(headName);
      // Nothing about the part is a page any more.
      expect(hashPath(page)).not.toContain("company/function");
    }
  });

  test("Enter and Space open the same chat as a click", async ({ page }) => {
    await openBoard(page);
    for (const key of ["Enter", "Space"]) {
      await page.goto("/#/");
      const finance = page.getByTestId("cofounder-map-finance");
      await finance.focus();
      // Focusing a part with no jobs opens nothing: the chat is the action.
      await expect(page.getByTestId("cofounder-map-stage")).toHaveAttribute(
        "data-active-part",
        "none",
      );
      await page.keyboard.press(key);
      await expect
        .poll(() => hashPath(page), { message: key })
        .toMatch(/^\/channels\//);
      await expect(page.getByTestId("chat-title")).toHaveText(/alice/);
    }
  });

  test("a failed chat says so and the part can be pressed again", async ({
    page,
  }) => {
    await openBoard(page, { openDmError: "relay refused the chat" });
    const finance = page.getByTestId("cofounder-map-finance");
    await finance.click();
    await expect(
      page.getByText(
        "The chat with the head of Finance could not be opened. Try again.",
      ),
    ).toBeVisible();
    // Still on the map, and nothing was navigated to.
    expect(hashPath(page)).toBe("/");
    await expect(page.getByTestId("cofounder-map-stage")).toBeVisible();

    // The keyboard path reports the same failure.
    await finance.focus();
    await page.keyboard.press("Enter");
    // The first message can still be on screen, so there may be two.
    await expect(
      page
        .getByText(
          "The chat with the head of Finance could not be opened. Try again.",
        )
        .first(),
    ).toBeVisible();
    expect(hashPath(page)).toBe("/");
  });

  test("a part without a head keeps its hire step or says who covers it", async ({
    page,
  }) => {
    await openBoard(page);
    // Brand is covered by Scout and has a named head to hire.
    await page.getByTestId("cofounder-map-brand").click();
    const card = page.getByTestId("cofounder-map-part-card");
    await expect(card).toContainText("Scout runs Brand for now.");
    await expect(page.getByTestId("cofounder-hire-head-brand")).toBeVisible();
    expect(hashPath(page)).toBe("/");
    // No link to the old part page.
    await expect(card.getByRole("link", { name: /^Open Brand$/ })).toHaveCount(
      0,
    );
    await card.getByRole("button", { name: "Close" }).click();
    await expect(page.getByTestId("cofounder-map-stage")).toHaveAttribute(
      "data-active-part",
      "none",
    );
  });

  test("hovering or focusing a part with no jobs opens nothing; Sales still opens its jobs", async ({
    page,
  }) => {
    await openBoard(page);
    const stage = page.getByTestId("cofounder-map-stage");
    await page.getByTestId("cofounder-map-finance").hover();
    await expect(stage).toHaveAttribute("data-active-part", "none");
    await page.getByTestId("cofounder-map-sales").hover();
    await expect(stage).toHaveAttribute("data-active-part", "sales");
    await expect(
      page.locator('[data-map-group="sales"][data-job]'),
    ).toHaveCount(2);
  });

  test("the phone map follows the same rule", async ({ page }) => {
    await installMockBridge(page, peopleFixture(), MAP_HOME_FLAG);
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/#/company/map");
    const phone = page.getByTestId("cofounder-map-phone");
    await expect(phone).toBeVisible();

    // Sales still expands to its jobs, without a link to its old page.
    await phone.getByTestId("cofounder-map-phone-sales").click();
    await expect(
      phone.getByTestId("cofounder-map-phone-job-sales-lead-finding"),
    ).toBeVisible();
    await expect(phone.getByRole("link", { name: /^Open Sales$/ })).toHaveCount(
      0,
    );

    // A part with a head opens the chat.
    await phone.getByTestId("cofounder-map-phone-finance").click();
    await expect.poll(() => hashPath(page)).toMatch(/^\/channels\//);
    await expect(page.getByTestId("chat-title")).toHaveText(/alice/);

    // A part with none shows its card, with the hire step.
    await page.goto("/#/company/map");
    await phone.getByTestId("cofounder-map-phone-customer_success").click();
    await expect(
      phone.getByRole("heading", { name: "Customer Success" }),
    ).toBeVisible();
    expect(hashPath(page)).toBe("/company/map");
  });
});

test.describe("Sales jobs", () => {
  test("Sales keeps Lead finding and Outreach and nothing else", async ({
    page,
  }) => {
    await installMockBridge(page, fixture(), MAP_HOME_FLAG);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto("/#/");
    await page.getByTestId("cofounder-map-sales").click();
    const names = await page
      .locator('[data-map-group="sales"][data-job]')
      .evaluateAll((nodes) =>
        nodes.map((node) => node.getAttribute("data-job")),
      );
    expect(names).toEqual(["sales:Lead finding", "sales:Outreach"]);
    for (const gone of ["calls", "follow-ups", "quotes", "closing"]) {
      await expect(
        page.getByTestId(`cofounder-map-job-sales-${gone}`),
      ).toHaveCount(0);
    }
  });

  test("the phone map lists the same two", async ({ page }) => {
    await installMockBridge(page, fixture());
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto("/#/company/map");
    await page.getByTestId("cofounder-map-phone-sales").click();
    await expect(
      page.locator('[data-testid^="cofounder-map-phone-job-sales-"]'),
    ).toHaveCount(2);
    for (const gone of ["calls", "follow-ups", "quotes", "closing"]) {
      await expect(
        page.getByTestId(`cofounder-map-phone-job-sales-${gone}`),
      ).toHaveCount(0);
    }
  });

  test("every Outreach desk tab is the one Outreach job in the top bar", async ({
    page,
  }) => {
    await prepareMapShell(page, {
      theme: "light",
      width: 1440,
      height: 900,
      featureEnabled: true,
    });
    for (const route of ["/leads", "/pipeline", "/discovery"]) {
      await page.goto(`/#${route}`);
      await expect(page.getByTestId("map-shell-trail")).toHaveText(
        route === "/discovery" ? "Sales/Lead finding" : "Sales/Outreach",
      );
    }
    for (const tab of ["pipeline", "chats", "needs-you", "discussion"]) {
      await page.goto("/#/");
      await page.goto(`/#/leads?outreachDeskTab=${tab}`);
      await expect(page.getByTestId("map-shell-trail")).toHaveText(
        "Sales/Outreach",
      );
    }
  });
});

test.describe("Agents directory", () => {
  test("the list goes to Team and no menu, link or search names it", async ({
    page,
  }) => {
    await prepareMapShell(page, {
      theme: "light",
      width: 1440,
      height: 900,
      featureEnabled: true,
    });
    await page.goto("/#/agents");
    await expect.poll(() => hashPath(page)).toBe("/team");
    await expect(page.getByTestId("agent-directory")).toHaveCount(0);
    await expect(page.getByTestId("agents-page-content")).toHaveCount(0);
    await page.goto("/#/agents?rows=10");
    await expect.poll(() => hashPath(page)).toBe("/team");

    // Nothing in the top bar, the profile menu or search offers "Agents".
    const bar = page.getByTestId("map-shell-bar");
    await expect(
      bar.getByRole("button", { name: "Agents", exact: true }),
    ).toHaveCount(0);
    await expect(bar.locator('a[href*="agents"]')).toHaveCount(0);
    await page.getByTestId("map-shell-avatar").click();
    await expect(
      page.getByTestId("profile-popover").getByText("Agents", { exact: true }),
    ).toHaveCount(0);
    await page.keyboard.press("Escape");
    await page.getByTestId("open-search").click();
    await expect(page.getByTestId("search-results")).toBeVisible();
    await expect(
      page.getByTestId("search-results").locator('a[href*="agents"]'),
    ).toHaveCount(0);
  });

  test("a link to one agent still lands on that agent's profile", async ({
    page,
  }) => {
    await installMockBridge(page, peopleFixtureForAgents(), MAP_HOME_FLAG);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto(`/#/agents?agent=${AYA_PUBKEY}`);
    await expect.poll(() => hashPath(page)).toBe(`/team/detail/${AYA_PUBKEY}`);
    await expect(page.getByTestId("agent-profile")).toBeVisible();
    await expect(page.getByTestId("agent-profile")).toContainText("Aya");
  });

  test("an old profile-panel address opens the profile on the map home", async ({
    page,
  }) => {
    await installMockBridge(page, peopleFixtureForAgents(), MAP_HOME_FLAG);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto(`/#/agents?profile=${AYA_PUBKEY}`);
    await expect.poll(() => hashPath(page)).toBe("/");
    await expect(page.getByTestId("map-profile-host")).toBeVisible();
    await expect(page.getByTestId("user-profile-panel")).toBeVisible();
  });
});

test.describe("Profile panel in the map shell", () => {
  test("docks over the live map, and closing leaves the map as it was", async ({
    page,
  }, testInfo) => {
    await installMockBridge(page, peopleFixtureForAgents(), MAP_HOME_FLAG);
    await page.setViewportSize({ width: 1728, height: 1117 });
    await page.goto(`/#/?profile=${AYA_PUBKEY}`);
    const host = page.getByTestId("map-profile-host");
    const panel = page.getByTestId("user-profile-panel");
    await expect(host).toBeVisible();
    await expect(panel).toBeVisible();
    // No cut screen sits behind it.
    await expect(page.getByTestId("home-inbox")).toHaveCount(0);
    await expect(page.getByTestId("agent-directory")).toHaveCount(0);
    expect(hashPath(page)).toBe("/");

    // The map stays drawn and usable on the left; the bar keeps its Map button.
    const stage = page.getByTestId("cofounder-map-stage");
    await expect(stage).toBeVisible();
    const mapButton = page.getByTestId("map-shell-map-button");
    await expect(mapButton).toBeVisible();
    await expect(page.getByTestId("map-shell-trail")).toContainText("Profile");
    // The panel sits on the right edge, above the map, not on a blank page.
    const stageBox = await stage.boundingBox();
    const panelBox = await panel.boundingBox();
    expect(stageBox && panelBox).toBeTruthy();
    expect(panelBox!.x + panelBox!.width).toBeGreaterThan(1728 - 4);
    expect(panelBox!.x).toBeGreaterThan(600);
    expect(stageBox!.width).toBeGreaterThan(1000);
    await page.screenshot({
      path: testInfo.outputPath("profile-docked-over-map.png"),
    });

    // Closing with the X leaves the map exactly as it was.
    await panel.getByTestId("auxiliary-panel-close").click();
    await expect(host).toHaveCount(0);
    await expect(stage).toBeVisible();
    expect(hashPath(page)).toBe("/");
    expect(new URL(page.url()).hash).not.toContain("profile=");
    await expect(page.getByTestId("map-shell-bar")).toHaveAttribute(
      "data-home",
      "true",
    );

    // Escape closes it too.
    await page.goto(`/#/?profile=${AYA_PUBKEY}`);
    await expect(panel).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(host).toHaveCount(0);
    await expect(stage).toBeVisible();
    expect(new URL(page.url()).hash).not.toContain("profile=");

    // So does the Map button.
    await page.goto(`/#/?profile=${AYA_PUBKEY}`);
    await expect(panel).toBeVisible();
    await mapButton.click();
    await expect(host).toHaveCount(0);
    await expect(stage).toBeVisible();
    expect(hashPath(page)).toBe("/");
  });

  test("a narrow screen gives the panel the page, with a way back", async ({
    page,
  }) => {
    await installMockBridge(page, peopleFixtureForAgents(), MAP_HOME_FLAG);
    await page.setViewportSize({ width: 600, height: 900 });
    await page.goto(`/#/?profile=${AYA_PUBKEY}`);
    await expect(page.getByTestId("map-profile-host")).toBeVisible();
    await expect(page.getByTestId("user-profile-panel")).toBeVisible();
    await page.getByTestId("auxiliary-panel-close").click();
    await expect(page.getByTestId("map-profile-host")).toHaveCount(0);
    await expect(page.getByTestId("cofounder-company-map")).toBeVisible();
  });
});

test.describe("Outreach desk", () => {
  test("shows Discussion as a plain tab and has no More menu", async ({
    page,
  }) => {
    await prepareMapShell(page, {
      theme: "light",
      width: 1440,
      height: 900,
      featureEnabled: true,
    });
    await page.goto("/#/leads");
    const tabs = page.getByTestId("map-outreach-desk-tabs");
    await expect(tabs).toBeVisible();
    await expect(tabs.getByTestId("map-outreach-tab-discussion")).toHaveText(
      "Discussion",
    );
    await expect(
      tabs.getByTestId("map-outreach-tab-discussion"),
    ).toHaveAttribute(
      "href",
      /whatsappDeskTab=discussion|outreachDeskTab=discussion/,
    );
    await expect(tabs.getByTestId("map-outreach-tab-more")).toHaveCount(0);
    await expect(tabs.getByRole("button", { name: /More/ })).toHaveCount(0);
    for (const gone of ["knowledge", "canvas", "files"]) {
      await expect(tabs.getByTestId(`map-outreach-tab-${gone}`)).toHaveCount(0);
    }
    await expect(tabs.getByRole("link")).toHaveText([
      /Needs you/,
      "Leads",
      "Lists",
      "Pipeline",
      /Chats/,
      "Discussion",
    ]);
  });
});

/**
 * With the bell gone, these are the unseen items that still light a signal in
 * the map top bar (the Channels and Chats dots), and the ones that light none.
 */
test.describe("signals left in the map top bar", () => {
  const SALES_ID = REFERENCE_CHANNEL_IDS.sales;
  const SCOUT = REFERENCE_AGENTS.scout.pubkey;
  const MUTE_KEY = `buzz-channel-mutes.v1:${OWNER_PUBKEY}`;

  async function openMapHomeWatching(
    page: Page,
    channelId: string,
    channelName: string,
  ) {
    await prepareMapShell(page, {
      theme: "light",
      width: 1440,
      height: 900,
      featureEnabled: true,
    });
    await page.goto(`/#/channels/${channelId}`);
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

  function emit(
    page: Page,
    input: {
      channelName: string;
      content: string;
      pubkey: string;
      mentionPubkeys?: string[];
      parentEventId?: string;
    },
  ) {
    return page.evaluate(
      (message) =>
        window.__BUZZ_E2E_EMIT_MOCK_MESSAGE__?.({
          ...message,
          createdAt: Math.floor(Date.now() / 1_000) + 60,
          kind: 9,
        }),
      input,
    );
  }

  const channelDot = (page: Page) => page.locator(".map-shell-channel-dot");
  const chatDot = (page: Page) => page.locator(".map-shell-chat-dot");

  test("an unread mention in a channel lights the Channels dot", async ({
    page,
  }) => {
    await openMapHomeWatching(page, SALES_ID, "Sales");
    await emit(page, {
      channelName: "Sales",
      content: "Can you look at this?",
      pubkey: SCOUT,
      mentionPubkeys: [OWNER_PUBKEY],
    });
    await expect(channelDot(page)).toBeVisible({ timeout: 15_000 });
    await expect(chatDot(page)).toHaveCount(0);
    await expect(page.getByTestId("map-shell-channels-button")).toHaveAttribute(
      "aria-label",
      "Channels, unread messages",
    );
  });

  test("an unread direct message lights the Chats dot", async ({ page }) => {
    await openMapHomeWatching(page, REFERENCE_CHANNEL_IDS.scoutDm, "Scout");
    await emit(page, {
      channelName: "Scout",
      content: "A direct message.",
      pubkey: SCOUT,
    });
    await expect(chatDot(page)).toBeVisible({ timeout: 15_000 });
    await expect(page.getByTestId("map-shell-chats-button")).toHaveAttribute(
      "aria-label",
      "Chats, unread messages",
    );
  });

  test("a reply in a thread I started lights the Channels dot", async ({
    page,
  }) => {
    await openMapHomeWatching(page, SALES_ID, "Sales");
    const root = await emit(page, {
      channelName: "Sales",
      content: "My own thread.",
      pubkey: OWNER_PUBKEY,
    });
    // My own message lights nothing.
    await page.waitForTimeout(1_500);
    await expect(channelDot(page)).toHaveCount(0);
    await emit(page, {
      channelName: "Sales",
      content: "A reply to my thread.",
      pubkey: SCOUT,
      parentEventId: root?.id,
    });
    await expect(channelDot(page)).toBeVisible({ timeout: 15_000 });
  });

  test("a reply in a thread I have no part in lights nothing once the channel was read", async ({
    page,
  }) => {
    await openMapHomeWatching(page, SALES_ID, "Sales");
    const root = await emit(page, {
      channelName: "Sales",
      content: "Someone else's thread.",
      pubkey: SCOUT,
    });
    await expect(channelDot(page)).toBeVisible({ timeout: 15_000 });
    // Read the channel, which clears the root's own dot.
    await page.goto(`/#/channels/${SALES_ID}`);
    await expect(page.getByTestId("message-timeline")).toContainText(
      "Someone else's thread.",
    );
    await page.goto("/#/");
    await expect(page.getByTestId("cofounder-company-map")).toBeVisible();
    await expect(channelDot(page)).toHaveCount(0);
    await emit(page, {
      channelName: "Sales",
      content: "A reply in it.",
      pubkey: SCOUT,
      parentEventId: root?.id,
    });
    await page.waitForTimeout(3_000);
    await expect(channelDot(page)).toHaveCount(0);
  });

  test.describe("a muted channel", () => {
    test.beforeEach(async ({ page }) => {
      await page.addInitScript(
        ({ key, id }) =>
          localStorage.setItem(
            key,
            JSON.stringify({
              version: 1,
              channels: { [id]: { muted: true, updatedAt: 1700000000 } },
            }),
          ),
        { key: MUTE_KEY, id: SALES_ID },
      );
    });

    test("a mention in it still lights the Channels dot", async ({ page }) => {
      await openMapHomeWatching(page, SALES_ID, "Sales");
      await emit(page, {
        channelName: "Sales",
        content: "Muted, but mentioning you.",
        pubkey: SCOUT,
        mentionPubkeys: [OWNER_PUBKEY],
      });
      await expect(channelDot(page)).toBeVisible({ timeout: 15_000 });
    });

    test("a plain message in it lights nothing", async ({ page }) => {
      await openMapHomeWatching(page, SALES_ID, "Sales");
      await emit(page, {
        channelName: "Sales",
        content: "Muted and plain.",
        pubkey: SCOUT,
      });
      await page.waitForTimeout(3_000);
      await expect(channelDot(page)).toHaveCount(0);
    });
  });
});
