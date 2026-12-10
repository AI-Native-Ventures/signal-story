import { expect, test, type Page } from "@playwright/test";
import {
  openR17BusinessSetup,
  r17Runtime,
  startR17AccountAuth,
} from "../helpers/onboarding";

// A person with no AI tools, or a returning owner on a new Mac, always lands on
// the Connect screen and nothing is saved or tested until they choose a route.

const bundled = r17Runtime("buzz-agent", "available", {
  status: "not_applicable",
});
const noClaude = r17Runtime("claude", "not_installed", { status: "unknown" });
const signedInClaude = r17Runtime("claude", "available", {
  status: "logged_in",
});

const mock = (extra: Record<string, unknown> = {}) => ({
  acpRuntimesCatalog: [bundled, noClaude],
  ...extra,
});

async function fillBusinessAndContinue(page: Page) {
  await page.getByLabel("Business name").fill("North Star");
  await page.getByLabel("Website").fill("northstar.example");
  await page
    .getByLabel("What does your business do?")
    .fill("An independent design studio.");
  await page.locator("#business-logo").setInputFiles({
    name: "north-star.svg",
    mimeType: "image/svg+xml",
    buffer: Buffer.from(
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="8" cy="8" r="8" fill="#6f56a8"/></svg>',
    ),
  });
  const continueButton = page.getByRole("button", { name: "Continue" });
  await expect(continueButton).toBeEnabled();
  await continueButton.click();
}

async function savedConfig(page: Page) {
  return page.evaluate(() =>
    window.__BUZZ_E2E_INVOKE_MOCK_COMMAND__?.("get_global_agent_config", null),
  );
}

async function commandPayloads(page: Page, command: string) {
  return page.evaluate(
    (name) =>
      (window.__BUZZ_E2E_COMMAND_PAYLOADS__ ?? []).filter(
        (entry) => entry.command === name,
      ),
    command,
  );
}

async function signInAsReturningOwner(page: Page) {
  await startR17AccountAuth(page, { mock: mock() });
  await page.route("**/api/communities/mine", (route) =>
    route.fulfill({
      json: {
        owner_pubkey: "deadbeef".repeat(8),
        communities: [
          {
            id: "owned-business",
            name: "Owned Business",
            slug: "owned-business",
            normalized_host: "owned-business.example.test",
            owner_pubkey: "deadbeef".repeat(8),
          },
        ],
      },
    }),
  );
  await page.getByLabel("Email address").fill("judge@example.com");
  await page
    .getByRole("textbox", { name: "Password" })
    .fill("correct-horse-12");
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(
    page.getByTestId("onboarding-business-owned-business"),
  ).toBeVisible();
}

test.describe("Connect for a new account", () => {
  test("a new account with no AI tools lands on Connect and saves nothing", async ({
    page,
  }) => {
    await openR17BusinessSetup(page, { mock: mock() });
    await fillBusinessAndContinue(page);

    await expect(page.getByTestId("onboarding-scene-connect")).toBeVisible();
    expect(await savedConfig(page)).toMatchObject({
      preferred_runtime: null,
      provider: null,
    });
    expect(
      await commandPayloads(page, "test_onboarding_connection"),
    ).toHaveLength(0);
  });

  test("Claude Code signed in keeps the Connect screen", async ({ page }) => {
    await openR17BusinessSetup(page, {
      mock: mock({ acpRuntimesCatalog: [bundled, signedInClaude] }),
    });
    await fillBusinessAndContinue(page);

    await expect(page.getByTestId("onboarding-scene-connect")).toBeVisible();
    expect(await savedConfig(page)).toMatchObject({ provider: null });
    expect(
      await commandPayloads(page, "test_onboarding_connection"),
    ).toHaveLength(0);
  });

  test("a returning owner on a new Mac still sees Connect", async ({
    page,
  }) => {
    await signInAsReturningOwner(page);
    await page.getByTestId("onboarding-business-owned-business").click();
    await expect(page.getByTestId("onboarding-scene-connect")).toBeVisible();
  });
});
