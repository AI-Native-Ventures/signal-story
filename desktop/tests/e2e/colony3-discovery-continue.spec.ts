import { mkdirSync } from "node:fs";
import path from "node:path";
import { expect, test, type Locator, type Page } from "@playwright/test";

import { installMockBridge } from "../helpers/bridge";
import { installDiscoveryImageMocks } from "../helpers/discoveryImages";
import { waitForAnimations } from "../helpers/animations";
import { answerFirstSearchWordOnly } from "./helpers/discoveryFirstWord";

const PROOF_DIR =
  process.env.COLONY3_DISCOVERY_CONTINUE_PROOF_DIR ??
  "test-results/colony3-discovery-continue";

const REAL_RUNNER = {
  referenceWorkspace: true,
  referenceWorkspaceDiscoveryStandIn: false,
} as const;

const EXISTING_LEAD_NAMES = [
  "The Olive House",
  "Form & Field",
  "The Sunday Edit",
  "Stillroom",
  "Gather House",
  "Common Ground Store",
];

type DiscoveryWindow = Window & {
  __discoveryCalls?: Array<Record<string, unknown>>;
  __locationCalls?: string[];
  __BUZZ_E2E_DISCOVERY_SEARCH__?: (
    request: Record<string, unknown>,
  ) => Promise<unknown>;
  __BUZZ_E2E_DISCOVERY_LOCATIONS__?: (request: {
    query: string;
  }) => Promise<unknown>;
};

async function installDiscoveryFixture(page: Page) {
  await page.addInitScript((existingNames) => {
    const w = window as DiscoveryWindow;
    const place = (id: string, name: string) => ({
      placeId: id,
      name,
      category: "Home goods store",
      address: `1 Main Road, ${name}`,
      city: "Kempton Park",
      state: "Gauteng",
      country: "South Africa",
      phone: "+27 11 555 0100",
      website: `https://${id}.example`,
      rating: 4.5,
      reviews: 20,
    });
    const initialNames = [
      "Aquila Counter",
      "Bracken Foundry",
      "Crown Sable",
      "Dovetail Orange",
      "Everest Cubed",
      "Fable Rocket",
      "Gossamer Onyx",
      "Hearth Quasar",
      "Iris Parchment",
      "Jasper Nebula",
      "Kestrel Marble",
    ];
    w.__discoveryCalls = [];
    w.__locationCalls = [];
    w.__BUZZ_E2E_DISCOVERY_LOCATIONS__ = async ({ query }) => {
      w.__locationCalls?.push(query);
      return {
        // A town with no suburb list, offered with two nearby places. A big
        // city searched suburb by suburb has its own test below.
        locations: [
          {
            label: "Kempton Park, Gauteng, South Africa",
            latitude: -26.0964,
            longitude: 28.2336,
            countryCode: "ZA",
            region: "Gauteng",
            kind: "city",
            boundingBox: [28.17, -26.15, 28.3, -26.03],
          },
          {
            label: "Benoni, Gauteng, South Africa",
            latitude: -26.1885,
            longitude: 28.3208,
            countryCode: "ZA",
            region: "Gauteng",
            kind: "suburb",
            boundingBox: [28.28, -26.23, 28.36, -26.15],
          },
          {
            label: "Edenvale, Gauteng, South Africa",
            latitude: -26.1406,
            longitude: 28.152,
            countryCode: "ZA",
            region: "Gauteng",
            kind: "suburb",
            boundingBox: [28.13, -26.16, 28.17, -26.12],
          },
        ],
      };
    };
    w.__BUZZ_E2E_DISCOVERY_SEARCH__ = async (request) => {
      w.__discoveryCalls?.push(request);
      if (request.location !== "Kempton Park, Gauteng, South Africa") {
        return {
          provider: "outscraper",
          places: [],
          estimatedCostUsd: 0.06,
          nextSkip: null,
        };
      }
      const skip = Number(request.skip ?? 0);
      if (skip < 100) {
        return {
          provider: "outscraper",
          // The first page saves 11 new businesses. The next four are all
          // existing leads, so five paid pages use the initial approval while
          // leaving the owner below the 100-prospect target.
          places:
            skip === 0
              ? [
                  ...Array.from({ length: 11 }, (_, index) =>
                    place(
                      `initial-${String(index + 1)}`,
                      initialNames[index] ?? `Initial Fixture ${String(index)}`,
                    ),
                  ),
                  ...Array.from({ length: 9 }, (_, index) =>
                    place(
                      `known-${String(index)}`,
                      existingNames[index % existingNames.length],
                    ),
                  ),
                ]
              : Array.from({ length: 20 }, (_, index) =>
                  place(
                    `known-${String(skip)}-${String(index)}`,
                    existingNames[index % existingNames.length],
                  ),
                ),
          estimatedCostUsd: 0.06,
          nextSkip: skip + 20,
        };
      }
      // The provider ends at skip 100. Pages asked ahead past it are empty.
      if (skip > 100) {
        return {
          provider: "outscraper",
          places: [],
          estimatedCostUsd: 0,
          nextSkip: null,
        };
      }
      return {
        provider: "outscraper",
        places: [
          place("continued-1", "Continuation Store One"),
          place("continued-2", "Continuation Store Two"),
          place("continued-3", "Continuation Store Three"),
        ],
        estimatedCostUsd: 0.06,
        nextSkip: null,
      };
    };
  }, EXISTING_LEAD_NAMES);
  await answerFirstSearchWordOnly(page);
}

async function openDiscovery(page: Page) {
  await installDiscoveryFixture(page);
  await installMockBridge(page, REAL_RUNNER);
  await page.goto("/#/discovery", { waitUntil: "domcontentloaded" });
  await expect(page.getByTestId("w10-discovery-page")).toBeVisible();
}

async function openCampaignDialog(page: Page) {
  await page
    .getByRole("textbox", { name: /Search industries/ })
    .fill("home decor");
  await page.getByRole("button", { name: "Find prospects" }).first().click();
  const typeDetails = page.getByTestId("discovery-type-details-dialog");
  await expect(typeDetails).toBeVisible();
  await typeDetails.getByRole("button", { name: /Find prospects/ }).click();
  const dialog = page.getByTestId("discovery-campaign-dialog");
  await expect(dialog).toBeVisible();
  return dialog;
}

async function chooseKemptonPark(dialog: Locator) {
  const input = dialog.getByRole("combobox", { name: "Location" });
  await input.fill("Kem");
  await expect(dialog.getByRole("option").first()).toBeVisible();
  await input.press("ArrowDown");
  await input.press("Enter");
  await expect(
    dialog.getByText(/Selected Kempton Park, Gauteng, South Africa/),
  ).toBeVisible();
}

async function approve(dialog: Locator) {
  await dialog.getByLabel("Prospect target").fill("100");
  await dialog
    .getByRole("checkbox", {
      name: "I approve this campaign’s maximum budget.",
    })
    .check();
  await dialog.getByRole("button", { name: /Approve & start/ }).click();
}

async function openFindMoreDialog(page: Page) {
  await page.getByRole("button", { name: /Find more/ }).click();
  const dialog = page.getByTestId("campaign-find-more-dialog");
  await expect(dialog).toBeVisible();
  return dialog;
}

async function startFindMore(dialog: Locator, amount: number, target: number) {
  const input = dialog.getByRole("spinbutton", {
    name: "How many more prospects?",
  });
  await input.fill(String(amount));
  await expect(dialog.getByText(`Target becomes ${target}.`)).toBeVisible();
  await dialog.getByRole("button", { name: "Start" }).click();
  await expect(dialog).toHaveCount(0);
}

async function searchCalls(page: Page) {
  return page.evaluate(
    () => (window as DiscoveryWindow).__discoveryCalls ?? [],
  );
}

async function campaignStorage(page: Page) {
  return page.evaluate(() => {
    const raw = window.localStorage.getItem(
      "colony:discovery-campaigns:v1:e2e-default-community",
    );
    return raw
      ? (JSON.parse(raw) as {
          currentId: string;
          campaigns: Array<{
            id: string;
            target: number;
            budgetUsd: number;
            spentUsd: number;
            pagesInRound: number;
          }>;
        })
      : null;
  });
}

async function seedTheme(page: Page, dark: boolean) {
  await page.emulateMedia({ colorScheme: dark ? "dark" : "light" });
  await page.addInitScript(
    (theme) => {
      window.localStorage.setItem("buzz-theme", theme);
      window.localStorage.setItem("buzz-follow-system", "false");
    },
    dark ? "buzz-dark" : "buzz",
  );
}

test.beforeEach(async ({ page }) => {
  await installDiscoveryImageMocks(page);
});

test("results already in Leads are not charged, and Find more raises the same campaign target", async ({
  page,
}) => {
  await openDiscovery(page);
  const firstDialog = await openCampaignDialog(page);
  await chooseKemptonPark(firstDialog);
  await expect(firstDialog.getByText("Maximum search budget")).toBeVisible();
  await expect(firstDialog.getByText("US$3.00", { exact: true })).toBeVisible();
  await expect(
    firstDialog.getByText(/US\$0\.03 per new prospect\./),
  ).toBeVisible();
  await expect(
    firstDialog.getByText(/Businesses already in your Leads are not charged\./),
  ).toBeVisible();
  await expect(firstDialog).not.toContainText("per 20 results");
  await expect(firstDialog).not.toContainText("US$0.30");
  await approve(firstDialog);

  await expect(page.getByTestId("w10-campaign-page")).toBeVisible();
  // 100 results were approved and used. 89 of them were already Leads, so
  // the run stops and asks before it searches further. A card that asks to
  // keep searching does not call the search complete.
  await expect(page.getByText("Found 11 of 100", { exact: true })).toBeVisible({
    timeout: 20_000,
  });
  await expect(
    page.getByText("11 of 100 found", { exact: true }),
  ).toBeVisible();
  await expect(page.getByText("Search complete", { exact: true })).toHaveCount(
    0,
  );
  // One short question, not a paragraph.
  await expect(
    page.getByText(
      "89 were already in your Leads and are free. Find the other 89?",
      { exact: true },
    ),
  ).toBeVisible();
  // Only the 11 new prospects are charged.
  await expect(
    page.getByText(/Search cost.*US\$0\.33.*US\$3\.00 approved/),
  ).toBeVisible();
  mkdirSync(PROOF_DIR, { recursive: true });
  await waitForAnimations(page);
  await page.screenshot({
    path: path.join(PROOF_DIR, "budget-ask-1440.png"),
  });
  const desktopSize = page.viewportSize();
  await page.setViewportSize({ width: 390, height: 844 });
  await waitForAnimations(page);
  await page.screenshot({
    path: path.join(PROOF_DIR, "budget-ask-390.png"),
  });
  if (desktopSize) await page.setViewportSize(desktopSize);
  // No row of nearby-area links: nearby areas are one question, asked only
  // once this area has run out.
  await expect(
    page.getByText("Search nearby areas", { exact: true }),
  ).toHaveCount(0);
  // The run title and meta row both keep the found and requested counts clear.
  await expect(
    page.getByText(/11 prospects found · 100 requested/),
  ).toHaveCount(0);
  await expect(
    page.getByRole("button", {
      name: "Benoni, Gauteng, South Africa",
    }),
  ).toHaveCount(0);
  expect((await searchCalls(page)).map((call) => call.skip)).toEqual([
    0, 20, 40, 60, 80,
  ]);
  const beforeFindMore = await campaignStorage(page);
  expect(beforeFindMore?.campaigns).toHaveLength(1);
  expect(beforeFindMore?.currentId).toBe(beforeFindMore?.campaigns[0]?.id);
  expect(beforeFindMore?.campaigns[0]?.budgetUsd).toBe(0.3);
  expect(beforeFindMore?.campaigns[0]?.spentUsd).toBe(0.3);

  const findMore = await openFindMoreDialog(page);
  const amount = findMore.getByRole("spinbutton", {
    name: "How many more prospects?",
  });
  await expect(amount).toHaveValue("100");
  await expect(findMore.getByText("Target becomes 200.")).toBeVisible();
  await expect(
    findMore.getByTestId("find-more-next-areas").getByRole("listitem").first(),
  ).toContainText("Aston Manor, Gauteng");
  await expect(findMore.getByTestId("find-more-cost")).toHaveText(
    "Up to US$6.00 additional search budget for this round.",
  );
  await startFindMore(findMore, 100, 200);

  // The chosen area resumes from its saved cursor, then nearby places start
  // with the nearest unsearched GeoNames point.
  await expect(page.getByText("Found 14 of 200", { exact: true })).toBeVisible({
    timeout: 20_000,
  });
  const callsAfterFindMore = (await searchCalls(page)).slice(5);
  expect(callsAfterFindMore.map((call) => call.skip)).toEqual([
    100,
    120,
    140,
    160,
    180,
    ...Array.from({ length: 9 }, () => 0),
  ]);
  const nearbyCalls = callsAfterFindMore.filter(
    (call) => call.location !== "Kempton Park, Gauteng, South Africa",
  );
  expect(nearbyCalls[0]?.location).toBe("Aston Manor, Gauteng, South Africa");
  expect(nearbyCalls).toHaveLength(9);
  expect(new Set(nearbyCalls.map((call) => call.location)).size).toBe(
    nearbyCalls.length,
  );
  await expect(page.getByRole("link", { name: "Prospects 14" })).toBeVisible();
  const afterFindMore = await campaignStorage(page);
  expect(afterFindMore?.campaigns).toHaveLength(1);
  expect(afterFindMore?.currentId).toBe(beforeFindMore?.currentId);
  expect(afterFindMore?.campaigns[0]?.target).toBe(200);
  expect(afterFindMore?.campaigns[0]?.budgetUsd).toBe(0.9);
  expect(afterFindMore?.campaigns[0]?.spentUsd).toBe(0.9);
  await expect(
    page.getByText(/Search cost.*US\$0\.42.*US\$6\.00 approved/),
  ).toBeVisible();
  await expect(page.getByRole("button", { name: /Find more/ })).toBeVisible();
});

test("the Find more box lists nearest unsearched places and lets the owner change the amount", async ({
  page,
}) => {
  await installDiscoveryFixture(page);
  // Maps lists 27 in Kempton Park, 25 in Aston Manor and 10 in Birchleigh.
  await page.addInitScript(() => {
    const w = window as DiscoveryWindow;
    const listed: Record<string, number> = {
      "Kempton Park, Gauteng, South Africa": 27,
      "Aston Manor, Gauteng, South Africa": 25,
      "Birchleigh, Gauteng, South Africa": 10,
    };
    w.__BUZZ_E2E_DISCOVERY_SEARCH__ = async (request) => {
      w.__discoveryCalls?.push(request);
      const area = String(request.location ?? "");
      const short = area.split(",")[0] ?? area;
      const total = listed[area] ?? 0;
      const skip = Number(request.skip ?? 0);
      const count = Math.max(0, Math.min(20, total - skip));
      return {
        provider: "outscraper",
        places: Array.from({ length: count }, (_, index) => {
          const n = skip + index + 1;
          return {
            placeId: `${short}-${String(n)}`,
            name: `${short} Interiors ${String(n)}`,
            category: "Home goods store",
            address: `${String(n)} Main Road, ${short}`,
            city: short,
            state: "Gauteng",
            country: "South Africa",
            phone: "+27 11 555 0100",
            website: `https://${short.toLowerCase()}-${String(n)}.example`,
            rating: 4.5,
            reviews: 20,
          };
        }),
        estimatedCostUsd: 0.06,
        nextSkip: skip + 20 < total ? skip + 20 : null,
      };
    };
  });
  await answerFirstSearchWordOnly(page);
  await installMockBridge(page, REAL_RUNNER);
  await page.goto("/#/discovery", { waitUntil: "domcontentloaded" });
  await expect(page.getByTestId("w10-discovery-page")).toBeVisible();
  const dialog = await openCampaignDialog(page);
  await chooseKemptonPark(dialog);
  await approve(dialog);

  await expect(page.getByTestId("w10-campaign-page")).toBeVisible();
  await expect(page.getByText("Found 27 of 100", { exact: true })).toBeVisible({
    timeout: 20_000,
  });
  // The result is not expanded until the owner opens Find more.
  expect(
    new Set((await searchCalls(page)).map((call) => call.location)),
  ).toEqual(new Set(["Kempton Park, Gauteng, South Africa"]));
  await expect(
    page.getByText("Search nearby areas", { exact: true }),
  ).toHaveCount(0);
  const before = await campaignStorage(page);
  expect(before?.campaigns).toHaveLength(1);

  mkdirSync(PROOF_DIR, { recursive: true });
  await waitForAnimations(page);
  await page.screenshot({ path: path.join(PROOF_DIR, "nearby-ask-1440.png") });
  const desktopSize = page.viewportSize();
  await page.setViewportSize({ width: 390, height: 844 });
  await waitForAnimations(page);
  await page.screenshot({ path: path.join(PROOF_DIR, "nearby-ask-390.png") });
  if (desktopSize) await page.setViewportSize(desktopSize);

  const findMore = await openFindMoreDialog(page);
  const amount = findMore.getByRole("spinbutton", {
    name: "How many more prospects?",
  });
  await expect(amount).toHaveValue("100");
  await expect(findMore.getByText("Target becomes 200.")).toBeVisible();
  const nextAreas = findMore
    .getByTestId("find-more-next-areas")
    .getByRole("listitem");
  await expect(nextAreas.nth(0)).toContainText("Aston Manor, Gauteng");
  await expect(nextAreas.nth(1)).toContainText("Birchleigh, Gauteng");
  await amount.fill("20");
  await expect(findMore.getByText("Target becomes 120.")).toBeVisible();
  await expect(findMore.getByTestId("find-more-cost")).toHaveText(
    "Up to US$1.20 additional search budget for this round.",
  );
  await findMore.getByRole("button", { name: "Start" }).click();
  await expect(findMore).toHaveCount(0);
  await expect(page.getByText("Found 62 of 120", { exact: true })).toBeVisible({
    timeout: 20_000,
  });
  await expect(
    page.getByText("62 of 120 found", { exact: true }),
  ).toBeVisible();
  await expect(page.getByRole("button", { name: /Find more/ })).toBeVisible();
  const areas: string[] = [];
  for (const call of await searchCalls(page)) {
    const area = String(call.location).split(",")[0] ?? "";
    if (areas.at(-1) !== area) areas.push(area);
  }
  expect(areas.slice(0, 3)).toEqual([
    "Kempton Park",
    "Aston Manor",
    "Birchleigh",
  ]);
  expect(new Set(areas).size).toBe(areas.length);
  const after = await campaignStorage(page);
  expect(after?.campaigns).toHaveLength(1);
  expect(after?.currentId).toBe(before?.currentId);
  expect(after?.campaigns[0]?.target).toBe(120);
  expect(after?.campaigns[0]?.budgetUsd).toBe(0.42);
  expect(after?.campaigns[0]?.spentUsd).toBe(0.42);
  await expect(page.getByRole("link", { name: "Prospects 62" })).toBeVisible();
  await expect(
    page.getByText(/Search cost.*US\$1\.86.*US\$3\.60 approved/),
  ).toBeVisible();
});

test("a whole city runs out: the search goes on suburb by suburb inside it, and asks only to go further", async ({
  page,
}) => {
  await installDiscoveryFixture(page);
  // Owner, 18 Nov 2026: whole-city searches stopped under 200. Maps ends one
  // search at about 100 to 150 places; suburbs list businesses it missed.
  await page.addInitScript(() => {
    const w = window as DiscoveryWindow;
    w.__BUZZ_E2E_DISCOVERY_LOCATIONS__ = async () => ({
      locations: [
        {
          label: "Johannesburg, Gauteng, South Africa",
          latitude: -26.2041,
          longitude: 28.0473,
          countryCode: "ZA",
          region: "Gauteng",
          kind: "city",
          boundingBox: [27.85, -26.35, 28.25, -26.0],
        },
      ],
    });
    const listed: Record<string, number> = {
      "Johannesburg, Gauteng, South Africa": 27,
      "Sandton, Johannesburg, Gauteng, South Africa": 25,
      "Randburg, Johannesburg, Gauteng, South Africa": 30,
      "Rosebank, Johannesburg, Gauteng, South Africa": 30,
      "Soweto, Johannesburg, Gauteng, South Africa": 20,
    };
    w.__BUZZ_E2E_DISCOVERY_SEARCH__ = async (request) => {
      w.__discoveryCalls?.push(request);
      const area = String(request.location ?? "");
      const short = area.split(",")[0] ?? area;
      const total = listed[area] ?? 0;
      const skip = Number(request.skip ?? 0);
      const count = Math.max(0, Math.min(20, total - skip));
      return {
        provider: "outscraper",
        places: Array.from({ length: count }, (_, index) => {
          const n = skip + index + 1;
          return {
            placeId: `${short}-${String(n)}`,
            name: `${short} Interiors ${String(n)}`,
            category: "Home goods store",
            address: `${String(n)} Main Road, ${short}`,
            city: short,
            state: "Gauteng",
            country: "South Africa",
            phone: "+27 11 555 0100",
            website: `https://${short.toLowerCase()}-${String(n)}.example`,
            rating: 4.5,
            reviews: 20,
          };
        }),
        estimatedCostUsd: 0.06,
        nextSkip: skip + 20 < total ? skip + 20 : null,
      };
    };
  });
  await answerFirstSearchWordOnly(page);
  await installMockBridge(page, REAL_RUNNER);
  await page.goto("/#/discovery", { waitUntil: "domcontentloaded" });
  await expect(page.getByTestId("w10-discovery-page")).toBeVisible();
  const dialog = await openCampaignDialog(page);
  const input = dialog.getByRole("combobox", { name: "Location" });
  await input.fill("Joh");
  await expect(dialog.getByRole("option").first()).toBeVisible();
  await input.press("ArrowDown");
  await input.press("Enter");
  await expect(
    dialog.getByText(/Selected Johannesburg, Gauteng, South Africa/),
  ).toBeVisible();
  await approve(dialog);

  // Johannesburg as a whole lists 27. The run went on to Sandton and
  // Randburg by itself, until the 100 approved results were used.
  await expect(page.getByTestId("w10-campaign-page")).toBeVisible();
  await expect(page.getByText("Found 72 of 100", { exact: true })).toBeVisible({
    timeout: 20_000,
  });
  await expect(page.getByText("Johannesburg + 2 suburbs")).toBeVisible();
  await expect(
    page.getByText("Find the other 28?", { exact: true }),
  ).toBeVisible();
  const firstAreas = new Set(
    (await searchCalls(page)).map((call) => String(call.location)),
  );
  expect(firstAreas).toEqual(
    new Set([
      "Johannesburg, Gauteng, South Africa",
      "Sandton, Johannesburg, Gauteng, South Africa",
      "Randburg, Johannesburg, Gauteng, South Africa",
    ]),
  );
  for (const call of await searchCalls(page)) {
    expect(call.coordinates, "searched by name, not from one point").toBe(
      undefined,
    );
  }
  mkdirSync(PROOF_DIR, { recursive: true });
  await waitForAnimations(page);
  await page.screenshot({ path: path.join(PROOF_DIR, "suburbs-ask-1440.png") });
  const desktopSize = page.viewportSize();
  await page.setViewportSize({ width: 390, height: 844 });
  await waitForAnimations(page);
  await page.screenshot({ path: path.join(PROOF_DIR, "suburbs-ask-390.png") });
  if (desktopSize) await page.setViewportSize(desktopSize);

  // Find more raises the target. The same search continues to the next
  // unsearched city suburb, Rosebank, with the newly approved budget.
  const findMore = await openFindMoreDialog(page);
  const nextAreas = findMore
    .getByTestId("find-more-next-areas")
    .getByRole("listitem");
  await expect(nextAreas.first()).toContainText("Rosebank, Gauteng");
  await startFindMore(findMore, 28, 128);
  await expect(page.getByText("Found 112 of 128", { exact: true })).toBeVisible(
    {
      timeout: 20_000,
    },
  );
  await expect(
    page.getByText("112 of 128 found", { exact: true }),
  ).toBeVisible();
  await expect(page.getByText(/Johannesburg \+/)).toBeVisible();
  await expect(page.getByRole("button", { name: /Find more/ })).toBeVisible();
  const stored = await campaignStorage(page);
  expect(stored?.campaigns).toHaveLength(1);
  expect(stored?.campaigns[0]?.target).toBe(128);
  const outside = (await searchCalls(page)).filter(
    (call) => !String(call.location).includes("Johannesburg"),
  );
  expect(outside, "nothing outside the city was searched").toEqual([]);
  await waitForAnimations(page);
  await page.screenshot({
    path: path.join(PROOF_DIR, "suburbs-done-1440.png"),
  });
  await page.setViewportSize({ width: 390, height: 844 });
  await waitForAnimations(page);
  await page.screenshot({ path: path.join(PROOF_DIR, "suburbs-done-390.png") });
});

test("location autocomplete refuses free text, then supports keyboard selection", async ({
  page,
}) => {
  await openDiscovery(page);
  const dialog = await openCampaignDialog(page);
  const input = dialog.getByRole("combobox", { name: "Location" });
  await input.fill("Kempton Park");
  await expect(dialog.getByRole("option").first()).toBeVisible();
  await dialog.getByRole("button", { name: /Approve & start/ }).click();
  await expect(dialog.getByRole("alert")).toHaveText(
    "Pick a place from the list before starting this search.",
  );
  expect(await searchCalls(page)).toHaveLength(0);

  await input.press("ArrowDown");
  await input.press("Enter");
  await expect(
    dialog.getByText(/Selected Kempton Park, Gauteng, South Africa/),
  ).toBeVisible();
});

for (const [width, height] of [
  [1440, 900],
  [390, 844],
] as const) {
  for (const dark of [false, true]) {
    const mode = dark ? "dark" : "light";
    test(`location picker fits its card at ${String(width)} ${mode}`, async ({
      page,
    }) => {
      await page.setViewportSize({ width, height });
      await seedTheme(page, dark);
      await openDiscovery(page);
      const dialog = await openCampaignDialog(page);
      const input = dialog.getByRole("combobox", { name: "Location" });
      await input.fill("Joh");
      await expect(dialog.getByRole("option").first()).toBeVisible();
      await expect
        .poll(() =>
          dialog.evaluate(
            (element) => element.scrollWidth <= element.clientWidth,
          ),
        )
        .toBe(true);
      mkdirSync(PROOF_DIR, { recursive: true });
      await waitForAnimations(page);
      await dialog.screenshot({
        path: path.join(
          PROOF_DIR,
          `location-picker-${String(width)}-${mode}.png`,
        ),
      });
    });
  }
}
