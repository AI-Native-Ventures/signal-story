// Behaviour of the Discovery screens (admin/Industry, admin/TypeDetails) in the screen harness, on the board fixtures.
// Run through `pnpm -C desktop test:screens --grep discovery` (the pixel check in ss-screens.browser.spec.ts covers the look).
import { expect, test } from "@playwright/test";

test.use({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 });

async function open(page: import("@playwright/test").Page, screen: string) {
  await page.goto(`/ss-harness.html?screen=${encodeURIComponent(screen)}`);
  await page.locator("[data-screen] > *").first().waitFor();
}

test.describe("discovery industry", () => {
  test("sector_chips_filter", async ({ page }) => {
    await open(page, "admin/Industry");
    const chips = page.getByRole("group", { name: "Sectors" });
    await expect(chips.getByRole("button")).toHaveText([
      "All types",
      "Makers & manufacturers",
      "Furniture & event hire",
      "Repair & upholstery",
      "Wholesale",
      "Shops & retailers",
    ]);
    await expect(page.getByText("5 sectors, 15 business types")).toBeVisible();
    // 15 cards, one of them already selected.
    await expect(
      page.getByRole("button", { name: "Select", exact: true }),
    ).toHaveCount(14);

    await chips.getByRole("button", { name: "Repair & upholstery" }).click();
    await expect(
      chips.getByRole("button", { name: "Repair & upholstery" }),
    ).toHaveAttribute("aria-pressed", "true");
    await expect(
      chips.getByRole("button", { name: "All types" }),
    ).toHaveAttribute("aria-pressed", "false");
    const cards = page.locator('[role="group"][aria-labelledby]');
    await expect(cards).toHaveCount(1);
    await expect(cards.first()).toContainText(
      "Furniture & Upholstery Repair Businesses",
    );

    await chips.getByRole("button", { name: "All types" }).click();
    await expect(cards).toHaveCount(15);
  });

  test("card_toggle", async ({ page }) => {
    await open(page, "admin/Industry");
    const bar = page.getByTestId("selection-bar");
    await expect(bar).toContainText("2 business types selected.");
    const card = page.getByRole("group", {
      name: "Bedroom furniture retailers",
    });
    await card.getByRole("button", { name: "Select", exact: true }).click();
    await expect(
      card.getByRole("button", { name: "Selected" }),
    ).toHaveAttribute("aria-pressed", "true");
    await expect(bar).toContainText("3 business types selected.");
    await expect(bar).toContainText("Bedroom furniture retailers");
    await card.getByRole("button", { name: "Selected" }).click();
    await expect(
      card.getByRole("button", { name: "Select", exact: true }),
    ).toHaveAttribute("aria-pressed", "false");
    await expect(bar).toContainText("2 business types selected.");
  });
});

test.describe("discovery type details", () => {
  test("three_tags_only", async ({ page }) => {
    await open(page, "admin/TypeDetails");
    await expect(
      page.getByText("Narrow the search. Pick up to 3 tags."),
    ).toBeVisible();
    const tags = page.getByRole("group", {
      name: "Narrow the search. Pick up to 3 tags.",
    });
    const picked = tags.locator('button[aria-pressed="true"]');
    await expect(picked).toHaveCount(2);
    await expect(tags.getByRole("button")).toHaveCount(10);

    await tags
      .getByRole("button", { name: "Leather furniture repair" })
      .click();
    await expect(picked).toHaveCount(3);
    // The 4th click is ignored and the other tags show disabled.
    const fourth = tags.getByRole("button", { name: "Foam replacement" });
    await expect(fourth).toHaveAttribute("aria-disabled", "true");
    await fourth.click({ force: true });
    await expect(fourth).toHaveAttribute("aria-pressed", "false");
    await expect(picked).toHaveCount(3);
    // A picked tag can still be dropped, which frees a place.
    await tags.getByRole("button", { name: "Car seat reupholstery" }).click();
    await expect(picked).toHaveCount(2);
    await expect(fourth).not.toHaveAttribute("aria-disabled", "true");

    await tags.getByRole("button", { name: "Show all 60" }).click();
    await expect(tags.getByRole("button")).toHaveCount(60);
  });
});
