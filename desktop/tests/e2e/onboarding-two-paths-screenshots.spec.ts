import { expect, test } from "@playwright/test";

import { waitForAnimations } from "../helpers/animations";
import {
  mockOpenRouterUnlinked,
  openR17ConnectionSetup,
  r17Runtime,
} from "../helpers/onboarding";

const SHOT_DIR =
  process.env.COLONY_TWO_PATHS_SHOT_DIR ?? "test-results/onboarding-two-paths";

for (const viewport of [
  { width: 1440, height: 900 },
  { width: 390, height: 844 },
]) {
  test(`Connect offers only Claude Code or Codex and Signal Story Agent at ${viewport.width}`, async ({
    page,
  }) => {
    await page.setViewportSize(viewport);
    await openR17ConnectionSetup(page, {
      runtimes: [
        r17Runtime("claude", "available", { status: "logged_in" }),
        r17Runtime("codex", "not_installed", { status: "unknown" }),
        r17Runtime("goose", "available", { status: "logged_in" }),
        r17Runtime("buzz-agent", "available", { status: "not_applicable" }),
      ],
    });
    const routes = page.getByRole("radiogroup", { name: "AI connection" });
    await expect(routes.getByRole("radio")).toHaveCount(2);
    await expect(
      routes.getByRole("radio", { name: "Claude Code or Codex", exact: true }),
    ).toBeChecked();
    const claude = page.getByTestId("onboarding-connect-runtime-claude");
    await expect(claude).toBeVisible();
    // A ready card says Installed once, not again at its foot.
    await expect(claude.getByText(/Installed/)).toHaveCount(1);
    await expect(
      page.getByTestId("onboarding-connect-runtime-codex"),
    ).toBeVisible();
    // There is no Skip: the way on is the connection test.
    const subscriptionSkip = page.getByTestId("onboarding-test-connection");
    await expect(subscriptionSkip).toBeVisible();
    await expect(
      page.getByTestId("onboarding-connect-runtime-goose"),
    ).toHaveCount(0);
    await expect(page.getByText(/^More tools \(/)).toHaveCount(0);
    await routes.scrollIntoViewIfNeeded();
    await waitForAnimations(page);
    await page.screenshot({
      path: `${SHOT_DIR}/01-claude-code-or-codex-${viewport.width}.png`,
    });
    if (viewport.width < 1440) {
      // At phone width Skip for now sits below the fold on this tab.
      await subscriptionSkip.scrollIntoViewIfNeeded();
      await waitForAnimations(page);
      await page.screenshot({
        path: `${SHOT_DIR}/01-claude-code-or-codex-skip-${viewport.width}.png`,
      });
      // Return to the top so the Colony Agent shot frames the same view.
      await subscriptionSkip.evaluate((element) => {
        for (let node = element.parentElement; node; node = node.parentElement)
          node.scrollTop = 0;
        window.scrollTo(0, 0);
      });
    }

    await mockOpenRouterUnlinked(page);
    await routes
      .getByRole("radio", { name: "Signal Story Agent", exact: true })
      .click();
    const colonyAgent = page.getByTestId("onboarding-colony-agent");
    await expect(
      colonyAgent.getByRole("button", {
        name: "Connect OpenRouter",
        exact: true,
      }),
    ).toBeEnabled();
    // Colony credits stay out of onboarding until the launch flag is on.
    await expect(colonyAgent).not.toContainText("Signal Story credits");
    await expect(page.getByTestId("onboarding-provider-key")).toHaveCount(0);
    await routes.scrollIntoViewIfNeeded();
    await waitForAnimations(page);
    await page.screenshot({
      path: `${SHOT_DIR}/02-colony-agent-${viewport.width}.png`,
    });
    const skip = page.getByTestId("onboarding-test-connection");
    await skip.scrollIntoViewIfNeeded();
    await expect(skip).toBeVisible();
    await waitForAnimations(page);
    await page.screenshot({
      path: `${SHOT_DIR}/03-colony-credits-and-skip-${viewport.width}.png`,
    });
  });
}
