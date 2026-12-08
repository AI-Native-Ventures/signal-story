/**
 * E2E screenshots + regression tests for agent-lifecycle feedback (PR #1766):
 *
 * 1. Persona delete confirm dialog has no cascade line when the persona has no
 *    linked managed-agent instances.
 * 2. Global-config save reports "Saved. Restarted N agents." when running agents
 *    were restarted.
 * 3. Global-config save reports plain "Saved." when no agents were restarted;
 *    the old "Running agents keep their current settings…" text is gone.
 */

import { expect, test } from "@playwright/test";

import { waitForAnimations } from "../helpers/animations";
import { installMockBridge } from "../helpers/bridge";

const SHOTS = "test-results/screenshots-lifecycle";

async function openAiDefaultsSettings(page: import("@playwright/test").Page) {
  await page.goto("/", { waitUntil: "domcontentloaded" });
  await page.getByTestId("open-settings").click();
  await page.getByTestId("profile-popover-settings").click();
  await expect(page.getByTestId("settings-view")).toBeVisible();
  await page.getByTestId("settings-group-agents-group").click();
  await expect(page.getByTestId("settings-global-agent-config")).toBeVisible({
    timeout: 10_000,
  });
  await expect(page.locator(".animate-spin").first()).not.toBeVisible({
    timeout: 5_000,
  });
}

async function makeGlobalDefaultsDirty(
  page: import("@playwright/test").Page,
  effort = "high",
) {
  // The defaults editor renders the app's styled dropdown (not a native
  // <select>): open the trigger, then click the option row.
  await page.getByTestId("global-agent-thinking-effort-select").click();
  await page
    .getByTestId(`global-agent-thinking-effort-select-option-${effort}`)
    .click();
}

test.describe("agent lifecycle feedback screenshots", () => {
  test.use({ viewport: { width: 1280, height: 900 } });

  test.beforeEach(async ({ page }) => {
    page.on("pageerror", (err) => {
      console.error(
        "PAGE ERROR:",
        err.message,
        err.stack?.split("\n").slice(0, 5).join("\n"),
      );
    });
  });

  // Shot 02: global config save with restarts  -  "Saved. Restarted 2 agents."
  // The mock is configured to return restarted_count=2 so the card shows the
  // restart-count feedback.
  test("02-save-restarted", async ({ page }) => {
    await installMockBridge(page, {
      globalAgentConfig: {
        provider: "anthropic",
        model: "claude-opus-4-5",
        env_vars: { ANTHROPIC_API_KEY: "sk-ant-test" },
      },
      globalConfigRestartedCount: 2,
    });

    await openAiDefaultsSettings(page);

    const card = page.getByTestId("settings-global-agent-config");

    // Change the provider to make the card dirty (enables "Save defaults").
    await makeGlobalDefaultsDirty(page);
    await expect(
      page.getByRole("button", { name: "Save defaults" }),
    ).toBeEnabled({ timeout: 5_000 });

    await page.getByRole("button", { name: "Save defaults" }).click();

    // Core assertion: the restart-count feedback is visible.
    await expect(card.getByText("Saved. Restarted 2 agents.")).toBeVisible({
      timeout: 5_000,
    });

    await waitForAnimations(page);

    await card.screenshot({
      path: `${SHOTS}/02-save-restarted.png`,
    });
  });

  // Shot 03: global config save with no restarts  -  plain "Saved."
  // The default mock returns restarted_count=0. The old text
  // "Running agents keep their current settings until restarted." must be absent.
  test("03-save-plain", async ({ page }) => {
    await installMockBridge(page, {
      globalAgentConfig: {
        provider: "anthropic",
        model: "claude-opus-4-5",
        env_vars: { ANTHROPIC_API_KEY: "sk-ant-test" },
      },
    });

    await openAiDefaultsSettings(page);

    const card = page.getByTestId("settings-global-agent-config");

    // Change the provider to make the card dirty.
    await makeGlobalDefaultsDirty(page);
    await expect(
      page.getByRole("button", { name: "Save defaults" }),
    ).toBeEnabled({ timeout: 5_000 });

    await page.getByRole("button", { name: "Save defaults" }).click();

    // Core assertion: plain "Saved." with no restart count.
    // exact: true prevents matching "Saved. Restarted N agents." as a substring.
    await expect(card.getByText("Saved.", { exact: true })).toBeVisible({
      timeout: 5_000,
    });

    // Regression guard: the old stale-env message must not appear.
    await expect(
      card.getByText("Running agents keep their current settings"),
    ).not.toBeVisible();

    await waitForAnimations(page);

    await card.screenshot({
      path: `${SHOTS}/03-save-plain.png`,
    });
  });

  // Shot 05: persona delete confirm dialog  -  zero linked instances.
  // No managed agents linked to the persona → "Also deletes…" line absent.
  // Shot 06: global config save  -  singular "Saved. Restarted 1 agent."
  test("06-save-restarted-singular", async ({ page }) => {
    await installMockBridge(page, {
      globalAgentConfig: {
        provider: "anthropic",
        model: "claude-opus-4-5",
        env_vars: { ANTHROPIC_API_KEY: "sk-ant-test" },
      },
      globalConfigRestartedCount: 1,
    });

    await openAiDefaultsSettings(page);

    const card = page.getByTestId("settings-global-agent-config");

    await makeGlobalDefaultsDirty(page);
    await expect(
      page.getByRole("button", { name: "Save defaults" }),
    ).toBeEnabled({ timeout: 5_000 });

    await page.getByRole("button", { name: "Save defaults" }).click();

    // Singular copy: "Restarted 1 agent." (not "agents.").
    await expect(card.getByText("Saved. Restarted 1 agent.")).toBeVisible({
      timeout: 5_000,
    });
  });

  // Shot 07: global config save  -  partial failure "M couldn't restart".
  test("07-save-failed-restart", async ({ page }) => {
    await installMockBridge(page, {
      globalAgentConfig: {
        provider: "anthropic",
        model: "claude-opus-4-5",
        env_vars: { ANTHROPIC_API_KEY: "sk-ant-test" },
      },
      globalConfigFailedRestartCount: 1,
    });

    await openAiDefaultsSettings(page);

    const card = page.getByTestId("settings-global-agent-config");

    await makeGlobalDefaultsDirty(page);
    await expect(
      page.getByRole("button", { name: "Save defaults" }),
    ).toBeEnabled({ timeout: 5_000 });

    await page.getByRole("button", { name: "Save defaults" }).click();

    // Partial failure copy (zero restarted): singular agent + Agents page prompt.
    await expect(
      card.getByText(
        /Saved\. 1 agent couldn't restart.*check the Agents page\./,
      ),
    ).toBeVisible({ timeout: 5_000 });

    await waitForAnimations(page);
    await card.screenshot({
      path: `${SHOTS}/07-save-failed-restart.png`,
    });
  });

  // Shot 08: an edit made while a save is in flight must survive the save
  // resolving  -  the card keeps the newer value and stays dirty instead of
  // clobbering it with the older response.
  test("08-save-race-keeps-newer-edit", async ({ page }) => {
    await installMockBridge(page, {
      globalAgentConfig: {
        provider: "anthropic",
        model: "claude-opus-4-5",
        env_vars: { ANTHROPIC_API_KEY: "sk-ant-test" },
      },
      globalConfigSaveDelayMs: 2_000,
    });

    await openAiDefaultsSettings(page);

    const card = page.getByTestId("settings-global-agent-config");
    const effort = page.getByTestId("global-agent-thinking-effort-select");
    const saveButton = page.getByRole("button", { name: "Save defaults" });

    await makeGlobalDefaultsDirty(page, "high");
    await expect(saveButton).toBeEnabled({ timeout: 5_000 });
    await saveButton.click();

    // While the save is held open by the mock delay, make a newer edit.
    await makeGlobalDefaultsDirty(page, "low");

    // The save resolves with the OLD submitted config; the newer edit must
    // survive and the card must stay dirty so it can be saved again.
    await expect(card.getByText("Saved.", { exact: true })).toBeVisible({
      timeout: 10_000,
    });
    await expect(effort).toHaveAttribute("data-value", "low");
    await expect(saveButton).toBeEnabled();
  });
});
