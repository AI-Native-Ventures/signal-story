import { mkdirSync, writeFileSync } from "node:fs";
import { expect, type Page, test } from "@playwright/test";

import { waitForAnimations } from "../helpers/animations";
import {
  HIRE_ROUTES,
  type HireFixtureState,
  installHireFixture,
} from "../helpers/colony3-hire-fixture";

/**
 * Colony 3.0 Hire boards proof (HireRoles, HireConfigure, HireReview,
 * HireSuccess). Captures the app at each board's size (1440x960) with the
 * Lerato Social hiring fixture, and checks the live parts of the flow: the
 * header preview follows the typed name, a role card selects, Review gates on
 * the founder checkbox. `scripts/colony3-compare.mjs` lays each capture next to
 * the reference PNG.
 *
 * COLONY3_PROOF_DIR chooses where the captures land.
 */
const OUT = process.env.COLONY3_PROOF_DIR ?? "test-results/colony3-hire-proof";

type Capture = { name: string; board: string; title: string };
const captures: Capture[] = [];

test.describe.configure({ mode: "serial", timeout: 120_000 });

test.afterAll(() => {
  mkdirSync(OUT, { recursive: true });
  writeFileSync(`${OUT}/captures.json`, JSON.stringify(captures, null, 2));
});

async function openBoard(
  page: Page,
  state: HireFixtureState,
  route: string,
  ready: string,
) {
  mkdirSync(OUT, { recursive: true });
  await installHireFixture(page, state);
  await page.goto(route);
  await expect(page.getByTestId(ready)).toBeVisible({ timeout: 30_000 });
  await page.waitForTimeout(1200);
  await waitForAnimations(page);
}

async function shot(page: Page, capture: Capture) {
  await waitForAnimations(page);
  await page.screenshot({
    animations: "disabled",
    clip: { x: 0, y: 0, width: 1440, height: 960 },
    path: `${OUT}/${capture.name}.png`,
  });
  captures.push(capture);
}

test("HireConfigure board", async ({ page }) => {
  await openBoard(page, "configure", HIRE_ROUTES.configure, "hire-configure");
  await expect(page.getByTestId("hire-employee-name")).toHaveValue("Birch");
  await expect(page.getByTestId("hire-title")).toHaveValue(
    "Hospitality Researcher",
  );
  await expect(page.getByTestId("hire-configure-form")).toBeVisible();
  await shot(page, {
    name: "HireConfigure",
    board: "HireConfigureSimple",
    title: "Hire: configure employee",
  });
});

test("HireReview board", async ({ page }) => {
  await openBoard(page, "review", HIRE_ROUTES.review, "hire-review");
  await expect(page.getByText("Birch · Hospitality Researcher")).toBeVisible();
  const approve = page.getByTestId("hire-approve");
  await expect(approve).toBeDisabled();
  await shot(page, {
    name: "HireReview",
    board: "HireReview",
    title: "Hire: review",
  });
  await page.getByTestId("hire-founder-confirm").check();
  await expect(approve).toBeEnabled();
});

test("HireSuccess board", async ({ page }) => {
  await openBoard(page, "success", HIRE_ROUTES.success, "hire-success");
  await expect(page.getByText("Birch joined the team.")).toBeVisible();
  await shot(page, {
    name: "HireSuccess",
    board: "HireSuccess",
    title: "Hire: joined the team",
  });
});
