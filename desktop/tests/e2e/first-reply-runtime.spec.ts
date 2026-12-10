import { expect, test } from "@playwright/test";
import { openR17ConnectionSetup, r17Runtime } from "../helpers/onboarding";
import { waitForAnimations } from "../helpers/animations";
import { mkdir } from "node:fs/promises";

const claude = r17Runtime("claude", "available", { status: "logged_in" });
const codex = r17Runtime("codex", "available", { status: "logged_in" });

async function installOpenRouterAccount(page: import("@playwright/test").Page) {
  await page.evaluate(() => {
    const internals = (
      window as unknown as {
        __TAURI_INTERNALS__: {
          invoke: (
            command: string,
            args?: Record<string, unknown>,
          ) => Promise<unknown>;
        };
      }
    ).__TAURI_INTERNALS__;
    const original = internals.invoke.bind(internals);
    internals.invoke = (command, args) =>
      command === "get_openrouter_connection"
        ? Promise.resolve({
            status: "connected",
            model: "provider-model",
            models: [],
            usage: null,
            freeUsed: null,
            limit: null,
            limitRemaining: null,
            freeRemaining: null,
            freeLimit: null,
            freeTier: true,
            failedRestarts: 0,
          })
        : original(command, args);
  });
}

test("Connect waits for the actual reply, then saves the selected runtime", async ({
  page,
}) => {
  await openR17ConnectionSetup(page, {
    runtimes: [claude, codex],
    mock: {
      discoverAgentModels: {
        supportsSwitching: true,
        models: [{ id: "actual-model", name: "Chosen model" }],
      },
      onboardingConnectionDelayMs: 400,
      startManagedAgentDelayMsByName: { Writer: 30_000, Researcher: 30_000 },
      onboardingConnectionResult: {
        reply: "A reply from the selected harness",
        model: "actual-model",
        startupMs: 80,
        totalMs: 400,
      },
    },
  });
  await page
    .getByTestId("onboarding-connect-runtime-codex")
    .getByRole("button", { name: /Codex/ })
    .click();
  await page.evaluate(() => {
    const internals = (
      window as unknown as {
        __TAURI_INTERNALS__: {
          invoke: (
            command: string,
            args?: Record<string, unknown>,
          ) => Promise<unknown>;
        };
      }
    ).__TAURI_INTERNALS__;
    const original = internals.invoke.bind(internals);
    internals.invoke = async (command, args) => {
      if (command !== "test_onboarding_connection")
        return original(command, args);
      const released = new Promise<void>((resolve) => {
        (
          window as unknown as { __COLONY_RELEASE_REPLY__: () => void }
        ).__COLONY_RELEASE_REPLY__ = resolve;
      });
      const reply = await original(command, args);
      await released;
      return reply;
    };
  });
  await page.getByTestId("onboarding-test-connection").click();
  await expect(page.getByTestId("onboarding-scene-testing")).toBeVisible();
  await expect(
    page.getByRole("status").filter({ hasText: "Waiting for Scout’s reply" }),
  ).toBeVisible();
  // Persistence follows the real reply: the first row reads as ready (nothing is
  // saved yet) and the third is the one still working.
  await expect(page.locator(".c3fr-steps li").first()).toContainText(
    "Connection ready",
  );
  await expect(page.locator(".c3fr-steps li").first()).toHaveAttribute(
    "data-state",
    "done",
  );
  await expect(page.locator('.c3fr-steps li[data-state="done"]')).toHaveCount(
    2,
  );
  await expect(page.locator(".c3fr-steps li").nth(2)).toHaveAttribute(
    "data-state",
    "working",
  );
  await expect(
    page.getByRole("heading", { name: "A first hello." }),
  ).toBeFocused();
  expect(
    await page.evaluate(
      () =>
        window.__BUZZ_E2E_COMMANDS__?.filter(
          (command) => command === "set_global_agent_config",
        ).length ?? 0,
    ),
  ).toBe(0);
  await expect(page.getByText("Connection verified")).toHaveCount(0);
  await page.evaluate(() =>
    (
      window as unknown as { __COLONY_RELEASE_REPLY__: () => void }
    ).__COLONY_RELEASE_REPLY__(),
  );
  await expect(page.getByTestId("onboarding-scene-connected")).toBeVisible();
  await expect(page.locator(".c3fr-reply-text")).toContainText(
    "A reply from the selected harness",
  );
  await expect(page.locator(".c3fr-reply-meta")).toContainText(
    "Codex · Chosen model",
  );
  const probe = await page.evaluate(() =>
    window.__BUZZ_E2E_COMMAND_PAYLOADS__?.find(
      (entry) => entry.command === "test_onboarding_connection",
    ),
  );
  expect(probe?.payload).toMatchObject({
    config: { preferred_runtime: "codex" },
  });
  const saved = await page.evaluate(async () =>
    window.__BUZZ_E2E_INVOKE_MOCK_COMMAND__?.("get_global_agent_config", null),
  );
  expect(saved).toMatchObject({
    preferred_runtime: "codex",
    model: null,
  });
  await page
    .getByRole("button", { name: "Open my Signal Story", exact: true })
    .click();
  await expect(page.getByTestId("app-sidebar")).toBeVisible();
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          window.__BUZZ_E2E_COMMAND_PAYLOADS__?.filter(
            (entry) => entry.command === "create_managed_agent",
          ).length ?? 0,
      ),
    )
    .toBe(1);
  const creations = await page.evaluate(() =>
    window.__BUZZ_E2E_COMMAND_PAYLOADS__?.filter(
      (entry) => entry.command === "create_managed_agent",
    ),
  );
  for (const creation of creations ?? [])
    expect(creation.payload).toMatchObject({
      input: { agentCommand: "codex", harnessOverride: true },
    });
  await page.getByTestId("channel-Welcome").click();
  await expect(page.getByTestId("message-timeline")).toContainText("Scout", {
    timeout: 5_000,
  });
  // The opener proves kickoff has run after channel initialization seeded Scout.
  // Both triggers must reuse the same managed identity, even after the first flight ends.
  expect(
    await page.evaluate(
      () =>
        window.__BUZZ_E2E_COMMAND_PAYLOADS__?.filter(
          (entry) => entry.command === "create_managed_agent",
        ).length ?? 0,
    ),
  ).toBe(1);
  const scouts = await page.evaluate(async () =>
    window.__BUZZ_E2E_INVOKE_MOCK_COMMAND__?.("list_managed_agents", null),
  );
  expect(scouts).toEqual([
    expect.objectContaining({
      persona_id: "builtin:fizz",
      team_id: "builtin-team:welcome",
      agent_command: "codex",
    }),
  ]);
  expect(
    await page.evaluate(
      () =>
        window.__BUZZ_E2E_COMMANDS__?.filter(
          (command) => command === "set_global_agent_config",
        ).length ?? 0,
    ),
  ).toBe(1);
});

for (const result of [
  { error: "Provider rejected authentication. Sign in again." },
  { reply: "", model: "actual-model" },
]) {
  test(`Connect rejects ${result.error ? "provider failure" : "an empty reply"}`, async ({
    page,
  }) => {
    await openR17ConnectionSetup(page, {
      runtimes: [claude],
      mock: { onboardingConnectionResult: result },
    });
    const before = await page.evaluate(async () =>
      window.__BUZZ_E2E_INVOKE_MOCK_COMMAND__?.(
        "get_global_agent_config",
        null,
      ),
    );
    await page.getByTestId("onboarding-test-connection").click();
    await expect(
      page.getByTestId("onboarding-scene-connection-error"),
    ).toBeVisible();
    await expect(page.getByText("Connection verified")).toHaveCount(0);
    expect(
      await page.evaluate(async () =>
        window.__BUZZ_E2E_INVOKE_MOCK_COMMAND__?.(
          "get_global_agent_config",
          null,
        ),
      ),
    ).toEqual(before);
    await expect(
      page.getByRole("button", { name: "Try again", exact: true }),
    ).toBeVisible();
  });
}

test("cancelling stops the native attempt, preserves settings and ignores a late reply", async ({
  page,
}) => {
  await openR17ConnectionSetup(page, {
    runtimes: [claude],
    mock: { onboardingConnectionDelayMs: 800 },
  });
  await page.getByTestId("onboarding-test-connection").click();
  await page.getByRole("button", { name: "Cancel test" }).click();
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          window.__BUZZ_E2E_COMMANDS__?.filter(
            (command) => command === "cancel_onboarding_connection_test",
          ).length ?? 0,
      ),
    )
    .toBeGreaterThan(0);
  await expect(page.getByTestId("onboarding-scene-connect")).toBeVisible();
  await expect(page.getByText("Connection verified")).toHaveCount(0);
  await page.getByTestId("onboarding-test-connection").click();
  await expect(page.getByTestId("onboarding-scene-connected")).toBeVisible();
  await page.getByRole("button", { name: "Change connection" }).click();
  await expect(page.getByTestId("onboarding-scene-connect")).toBeVisible();
});

for (const route of ["Saved in Settings", "OpenRouter"]) {
  test(`${route} proof labels the tested bundled runtime after choosing Claude`, async ({
    page,
  }) => {
    const openRouter = route === "OpenRouter";
    await openR17ConnectionSetup(page, {
      runtimes: [
        claude,
        r17Runtime("buzz-agent", "available", { status: "not_applicable" }),
      ],
      mock: {
        globalAgentConfig: {
          preferred_runtime: "buzz-agent",
          provider: openRouter ? "openrouter" : "anthropic",
          model: "provider-model",
          env_vars: {
            ANTHROPIC_API_KEY: "fixture",
            OPENROUTER_API_KEY: "fixture",
            OPENAI_COMPAT_API_KEY: "fixture",
          },
        },
      },
    });
    // Claude is the only ready app, so it is already the one selected.
    await expect(
      page.getByTestId("onboarding-connect-runtime-claude"),
    ).toContainText("Installed · signed in");
    if (openRouter) await installOpenRouterAccount(page);
    await page
      .getByRole("radio", { name: "Signal Story Agent", exact: true })
      .click();
    await page.getByTestId("onboarding-test-connection").click();
    await expect(page.getByTestId("onboarding-scene-connected")).toBeVisible();
    await expect(page.locator(".c3fr-reply-meta")).toContainText(
      "Signal Story Agent · fixture-model",
    );
    await expect(page.locator(".c3fr-reply-meta")).not.toContainText(
      "Claude Code",
    );
    const request = await page.evaluate(() =>
      window.__BUZZ_E2E_COMMAND_PAYLOADS__?.find(
        (entry) => entry.command === "test_onboarding_connection",
      ),
    );
    expect(request?.payload).toMatchObject({
      config: {
        preferred_runtime: "buzz-agent",
        model: "provider-model",
        provider: openRouter ? "openrouter" : "anthropic",
      },
    });
  });
}

test("OpenRouter does not test another provider's saved connection", async ({
  page,
}) => {
  await openR17ConnectionSetup(page, {
    runtimes: [
      claude,
      r17Runtime("buzz-agent", "available", { status: "not_applicable" }),
    ],
    mock: {
      globalAgentConfig: {
        preferred_runtime: "buzz-agent",
        provider: "anthropic",
        model: "provider-model",
        env_vars: { ANTHROPIC_API_KEY: "fixture" },
      },
    },
  });
  await installOpenRouterAccount(page);
  await page
    .getByRole("radio", { name: "Signal Story Agent", exact: true })
    .click();
  const panel = page.getByTestId("openrouter-connection");
  await expect(panel.getByText("Connected", { exact: true })).toBeVisible();
  // The saved Anthropic setup is tested as itself: the panel has no test
  // button of its own, and the one Test button sends the saved config.
  await expect(
    panel.getByRole("button", { name: "Test connection", exact: true }),
  ).toHaveCount(0);
  await expect(page.getByTestId("onboarding-colony-agent-saved")).toBeVisible();
  await expect(page.getByTestId("onboarding-test-connection")).toBeEnabled();
  await page.getByTestId("onboarding-test-connection").click();
  await expect(page.getByTestId("onboarding-scene-connected")).toBeVisible();
  const request = await page.evaluate(() =>
    window.__BUZZ_E2E_COMMAND_PAYLOADS__?.find(
      (entry) => entry.command === "test_onboarding_connection",
    ),
  );
  expect(request?.payload).toMatchObject({
    config: { provider: "anthropic", model: "provider-model" },
  });
});

test("Welcome exposes recovery when the saved runtime disappears, then retries provisioning", async ({
  page,
}) => {
  await openR17ConnectionSetup(page, { runtimes: [claude] });
  await page.getByTestId("onboarding-test-connection").click();
  await expect(page.getByTestId("onboarding-scene-connected")).toBeVisible();
  await page.evaluate(async () => {
    await window.__BUZZ_E2E_INVOKE_MOCK_COMMAND__?.("set_global_agent_config", {
      config: {
        preferred_runtime: "codex",
        model: null,
        provider: null,
        env_vars: {},
      },
    });
  });
  await page
    .getByRole("button", { name: "Open my Signal Story", exact: true })
    .click();
  await page.getByTestId("channel-Welcome").click();
  const recovery = page.getByTestId("welcome-kickoff-recovery");
  await expect(recovery).toBeVisible();
  await expect(
    page.getByTestId("welcome-composer-guide-banner"),
  ).not.toContainText("Setting up Scout");
  await expect(recovery).toContainText("reconnect");
  await expect(
    recovery.getByRole("button", { name: "Open AI settings" }),
  ).toBeVisible();
  expect(
    await page.evaluate(
      () =>
        window.__BUZZ_E2E_COMMANDS__?.filter(
          (command) => command === "create_managed_agent",
        ).length ?? 0,
    ),
  ).toBe(0);
  await page.evaluate(async () => {
    await window.__BUZZ_E2E_INVOKE_MOCK_COMMAND__?.("set_global_agent_config", {
      config: {
        preferred_runtime: "claude",
        model: null,
        provider: null,
        env_vars: {},
      },
    });
  });
  const discoveryBeforeRetry = await page.evaluate(
    () =>
      window.__BUZZ_E2E_COMMAND_PAYLOADS__?.filter(
        (entry) =>
          entry.command === "discover_acp_providers" &&
          (entry.payload as { force?: boolean })?.force,
      ).length ?? 0,
  );
  await recovery.getByRole("button", { name: "Retry" }).click();
  await expect(page.getByTestId("message-timeline")).toContainText("Scout");
  await expect(recovery).toHaveCount(0);
  expect(
    await page.evaluate(
      () =>
        window.__BUZZ_E2E_COMMAND_PAYLOADS__?.filter(
          (entry) =>
            entry.command === "discover_acp_providers" &&
            (entry.payload as { force?: boolean })?.force,
        ).length ?? 0,
    ),
  ).toBeGreaterThan(discoveryBeforeRetry);
});

const OTHER_HARNESSES = [
  "cursor",
  "devin",
  "omp",
  "grok",
  "opencode",
  "kimi",
  "amp",
  "hermes",
  "openclaw",
  "goose",
];

test("harnesses beyond Claude Code and Codex stay out of onboarding", async ({
  page,
}) => {
  await openR17ConnectionSetup(page, {
    runtimes: OTHER_HARNESSES.map((id) => ({
      ...r17Runtime("claude", "available", { status: "logged_in" }),
      id,
      label: id,
      command: id,
    })),
    // A preference saved from Settings for another harness is not adopted.
    mock: {
      globalAgentConfig: {
        preferred_runtime: "goose",
        provider: null,
        model: null,
        env_vars: {},
      },
    },
  });
  for (const id of OTHER_HARNESSES)
    await expect(
      page.getByTestId(`onboarding-connect-runtime-${id}`),
    ).toHaveCount(0);
  await expect(page.getByTestId("onboarding-acp-empty")).toContainText(
    "Claude Code and Codex are not available.",
  );
  await expect(page.getByTestId("onboarding-test-connection")).toBeDisabled();
  await expect(
    page.getByRole("button", { name: "Skip for now", exact: true }),
  ).toHaveCount(0);
});

for (const id of ["claude", "codex", "buzz-agent"]) {
  test(`selected ${id} reaches the real Connect request without a bundled fallback`, async ({
    page,
  }) => {
    // Only the bundled agent is judged by provider config.
    const providerRuntime = id === "buzz-agent";
    const runtime = {
      ...r17Runtime("claude", "available", {
        status: providerRuntime ? "not_applicable" : "logged_in",
      }),
      id,
      label: id,
      command: id,
    };
    await openR17ConnectionSetup(page, {
      runtimes: [runtime],
      mock: {
        globalAgentConfig: {
          preferred_runtime: id,
          provider: providerRuntime ? "anthropic" : null,
          model: providerRuntime ? "provider-model" : null,
          env_vars: providerRuntime ? { ANTHROPIC_API_KEY: "fixture" } : {},
        },
      },
    });
    if (providerRuntime) {
      // Colony Agent is its own path; its saved Settings setup is tested there.
      await page
        .getByRole("radio", { name: "Signal Story Agent", exact: true })
        .click();
      await expect(
        page.getByTestId("onboarding-colony-agent-saved"),
      ).not.toContainText("Signed in");
      await page.getByTestId("onboarding-test-connection").click();
    } else await page.getByTestId("onboarding-test-connection").click();
    await expect(page.getByTestId("onboarding-scene-connected")).toBeVisible();
    const request = await page.evaluate(() =>
      window.__BUZZ_E2E_COMMAND_PAYLOADS__?.find(
        (entry) => entry.command === "test_onboarding_connection",
      ),
    );
    expect(request?.payload).toMatchObject({
      config: {
        preferred_runtime: id,
        model: providerRuntime ? "provider-model" : null,
      },
    });
    const saved = await page.evaluate(async () =>
      window.__BUZZ_E2E_INVOKE_MOCK_COMMAND__?.(
        "get_global_agent_config",
        null,
      ),
    );
    expect(saved).toMatchObject({
      preferred_runtime: id,
      model: providerRuntime ? "provider-model" : null,
    });
  });
}

for (const viewport of [
  { width: 1728, height: 1117 },
  { width: 1440, height: 900 },
]) {
  test(`first reply reference comparison ${viewport.width}`, async ({
    page,
    context,
  }) => {
    test.skip(
      !process.env.COLONY_REFERENCE_URL,
      "Local frozen-reference capture only",
    );
    const proofDir =
      process.env.COLONY_PROOF_DIR ?? "test-results/first-reply-proof";
    await mkdir(proofDir, { recursive: true });
    await page.setViewportSize(viewport);
    await openR17ConnectionSetup(page, {
      runtimes: [claude],
      mock: { onboardingConnectionDelayMs: 2000 },
    });
    await page.getByTestId("onboarding-test-connection").click();
    await expect(page.getByTestId("onboarding-scene-testing")).toBeVisible();
    await expect(
      page.getByRole("status").filter({ hasText: "Waiting for Scout’s reply" }),
    ).toBeVisible();
    await waitForAnimations(page);
    await page.screenshot({
      path: `${proofDir}/app-testing-${viewport.width}.png`,
    });
    await expect(page.getByTestId("onboarding-scene-connected")).toBeVisible();
    await waitForAnimations(page);
    await page.screenshot({
      path: `${proofDir}/app-connected-${viewport.width}.png`,
    });
    const reference = await context.newPage();
    await reference.setViewportSize(viewport);
    for (const scene of ["testing", "connected"]) {
      await reference.goto(`${process.env.COLONY_REFERENCE_URL}#${scene}`);
      // The frozen prototype reads its route on load, not hashchange.
      await reference.reload();
      if (scene === "connected")
        await expect(reference.getByText("Connection verified")).toBeVisible();
      await waitForAnimations(reference);
      await reference.screenshot({
        path: `${proofDir}/reference-${scene}-${viewport.width}.png`,
      });
    }
    await reference.close();
  });
}

test("an unavailable connection cannot enter the app without a tested connection", async ({
  page,
}) => {
  await openR17ConnectionSetup(page, { runtimes: [] });
  await expect(page.getByTestId("onboarding-test-connection")).toBeDisabled();
  await expect(
    page.getByRole("button", { name: "Open my Signal Story", exact: true }),
  ).toHaveCount(0);
  await expect(page.getByTestId("app-sidebar")).toHaveCount(0);
  // There is no Skip: every path ends in the connection test.
  await expect(
    page.getByRole("button", { name: "Skip for now", exact: true }),
  ).toHaveCount(0);
});

test("verified Claude reply reaches Welcome before a delayed managed start despite a stale auth catalog", async ({
  page,
}) => {
  const reply =
    "I'm Scout. Welcome to North Star. Your independent design studio is ready. What shall we work on first?";
  await openR17ConnectionSetup(page, {
    runtimes: [claude],
    mock: {
      onboardingConnectionResult: {
        reply,
        model: "sonnet",
        startupMs: 10,
        totalMs: 20,
      },
      startManagedAgentDelayMsByName: { Scout: 15_000 },
    },
  });
  await page.getByTestId("onboarding-test-connection").click();
  await expect(page.getByTestId("onboarding-scene-connected")).toBeVisible();
  await page.evaluate(() => {
    const original = window.__TAURI_INTERNALS__.invoke.bind(
      window.__TAURI_INTERNALS__,
    );
    window.__TAURI_INTERNALS__.invoke = async (command, args) => {
      if (command === "get_global_agent_config")
        await new Promise((resolve) => setTimeout(resolve, 400));
      if (command === "discover_acp_providers")
        await new Promise((resolve) => setTimeout(resolve, 1500));
      const result = await original(command, args);
      if (command === "discover_acp_providers" && Array.isArray(result))
        return result.map((runtime) => ({
          ...runtime,
          auth_status: { status: "unknown" },
        }));
      return result;
    };
  });
  const openedAt = Date.now();
  await page
    .getByRole("button", { name: "Open my Signal Story", exact: true })
    .click();
  await expect(page.getByTestId("app-sidebar")).toBeVisible();
  await expect(page.getByTestId("message-timeline")).toContainText(reply, {
    timeout: 10_000,
  });
  expect(Date.now() - openedAt).toBeLessThan(15_000);
  await expect(page.getByTestId("message-timeline")).not.toContainText("Fizz");
  await expect(page.getByTestId("message-timeline")).not.toContainText(
    "connect your AI in Settings",
  );
  const payloads = await page.evaluate(
    () => window.__BUZZ_E2E_COMMAND_PAYLOADS__ ?? [],
  );
  const testPayload = payloads.find(
    (entry) => entry.command === "test_onboarding_connection",
  )?.payload;
  expect(testPayload).toMatchObject({
    business: {
      name: "North Star",
      website: "northstar.example",
      description: "An independent design studio.",
    },
  });
  const created = payloads.find(
    (entry) => entry.command === "create_managed_agent",
  )?.payload as {
    input?: {
      envVars?: Record<string, string>;
      parallelism?: number;
      agentCommand?: string;
    };
  };
  expect(created.input?.agentCommand).toBe("claude");
  expect(created.input?.parallelism).toBe(1);
  expect(
    JSON.parse(created.input?.envVars?.COLONY_BUSINESS_PROFILE ?? "null"),
  ).toMatchObject({
    name: "North Star",
    description: "An independent design studio.",
  });
  expect(
    payloads.filter((entry) => entry.command === "test_onboarding_connection"),
  ).toHaveLength(1);
});

test("a failed Scout start can retry after its verified intro was delivered", async ({
  page,
}) => {
  const reply =
    "I'm Scout. Welcome to North Star. What shall we work on first?";
  await openR17ConnectionSetup(page, {
    runtimes: [claude],
    mock: {
      onboardingConnectionResult: {
        reply,
        model: "sonnet",
        startupMs: 10,
        totalMs: 20,
      },
    },
  });
  await page.getByTestId("onboarding-test-connection").click();
  await expect(page.getByTestId("onboarding-scene-connected")).toBeVisible();
  await page.evaluate(() => {
    const original = window.__TAURI_INTERNALS__.invoke.bind(
      window.__TAURI_INTERNALS__,
    );
    let rejected = false;
    window.__TAURI_INTERNALS__.invoke = async (command, args) => {
      if (command === "start_managed_agent" && !rejected) {
        rejected = true;
        throw new Error("The connection was interrupted.");
      }
      return original(command, args);
    };
  });
  await page
    .getByRole("button", { name: "Open my Signal Story", exact: true })
    .click();
  await expect(page.getByTestId("message-timeline")).toContainText(reply);
  const retry = page.getByRole("button", { name: "Retry", exact: true });
  await expect(retry).toBeVisible();
  await retry.click();
  await expect(retry).toHaveCount(0);
  await expect
    .poll(() =>
      page.evaluate(async () => {
        const agents = await window.__TAURI_INTERNALS__.invoke(
          "list_managed_agents",
        );
        return agents.find((agent) => agent.name === "Scout")?.status;
      }),
    )
    .toBe("running");
  await expect(
    page.getByTestId("message-timeline").getByText(reply, { exact: true }),
  ).toHaveCount(1);
});
