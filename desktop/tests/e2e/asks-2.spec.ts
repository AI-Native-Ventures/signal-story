import { expect, test } from "@playwright/test";
import { bytesToHex } from "@noble/hashes/utils.js";
import { generateSecretKey, getPublicKey } from "nostr-tools/pure";

import type { RelayEvent } from "../../src/shared/api/types";
import { KIND_STREAM_MESSAGE } from "../../src/shared/constants/kinds";
import { installMockBridge, TEST_IDENTITIES } from "../helpers/bridge";

const HIRE_PERSONA_ID = "company-role-operations";
type MockBridgeOptions = NonNullable<Parameters<typeof installMockBridge>[1]>;

async function openAskThread(
  page: import("@playwright/test").Page,
  askActionErrors: string[] = [],
  openThread = true,
  personas?: MockBridgeOptions["personas"],
  companyMemberPositionEvents?: MockBridgeOptions["companyMemberPositionEvents"],
  relaySecret = generateSecretKey(),
  employeeAllowanceHeads?: MockBridgeOptions["employeeAllowanceHeads"],
  relayMembers?: MockBridgeOptions["relayMembers"],
) {
  await page.setViewportSize({ width: 1440, height: 900 });
  const relaySelf = getPublicKey(relaySecret);
  await installMockBridge(page, {
    relaySelf,
    companyAskRelayPrivateKeyHex: bytesToHex(relaySecret),
    companyHireRelayPrivateKeyHex: bytesToHex(relaySecret),
    askActionErrors,
    relayRequiresMembership: true,
    ...(personas ? { personas } : {}),
    ...(companyMemberPositionEvents ? { companyMemberPositionEvents } : {}),
    ...(employeeAllowanceHeads ? { employeeAllowanceHeads } : {}),
    ...(relayMembers ? { relayMembers } : {}),
  });
  await page.goto("/#/");
  await page.waitForFunction(() => {
    const testWindow = window as Window & {
      __BUZZ_E2E_EMIT_MOCK_MESSAGE__?: unknown;
    };
    return typeof testWindow.__BUZZ_E2E_EMIT_MOCK_MESSAGE__ === "function";
  });

  const thread = await page.evaluate(
    ({ kind }) => {
      const testWindow = window as Window & {
        __BUZZ_E2E_EMIT_MOCK_MESSAGE__?: (input: {
          channelName: string;
          content: string;
          kind: number;
          parentEventId?: string;
        }) => RelayEvent;
      };
      const emit = testWindow.__BUZZ_E2E_EMIT_MOCK_MESSAGE__;
      if (!emit) throw new Error("The mock message seam is unavailable.");
      const root = emit({
        channelName: "general",
        content:
          "# Launch discussion\nShare the question that needs a decision.",
        kind,
      });
      const reply = emit({
        channelName: "general",
        content: "The third option has the clearest launch path.",
        kind,
        parentEventId: root.id,
      });
      const channelId = root.tags.find((tag) => tag[0] === "h")?.[1];
      if (!channelId) throw new Error("The seeded thread has no channel tag.");
      return { channelId, replyId: reply.id, rootId: root.id };
    },
    { kind: KIND_STREAM_MESSAGE },
  );

  await page.goto(
    openThread
      ? `/#/channels/${thread.channelId}?messageId=${thread.rootId}&threadRootId=${thread.rootId}&thread=${thread.rootId}`
      : `/#/channels/${thread.channelId}`,
  );
  if (openThread) {
    await expect(page.getByTestId("message-thread-panel")).toBeVisible();
  }
  return { ...thread, relaySelf, relaySecret };
}

test("raise an ask from the message composer and retry the same signed action", async ({
  page,
}) => {
  const thread = await openAskThread(
    page,
    ["Temporary relay write failure"],
    false,
  );
  await page.getByTestId("raise-ask-from-composer").click();
  await expect(
    page.getByRole("heading", { name: "Raise an ask" }),
  ).toBeVisible();
  await page
    .getByLabel("What needs a response?")
    .fill("Approve the launch outline");
  await page.getByLabel("Context").fill("The draft and owner notes are ready.");
  await page
    .getByLabel("Response from")
    .selectOption(TEST_IDENTITIES.bob.pubkey);
  await page.getByRole("button", { name: "Send ask" }).click();

  await expect(page.getByRole("alert")).toContainText(
    "Temporary relay write failure",
  );
  await expect(page.getByLabel("What needs a response?")).toHaveValue(
    "Approve the launch outline",
  );
  await expect(page.getByLabel("Response from")).toHaveValue(
    TEST_IDENTITIES.bob.pubkey,
  );
  const signedAskActions = await page.evaluate(() => {
    const testWindow = window as Window & {
      __BUZZ_E2E_SIGNED_EVENTS__?: Array<{ kind: number }>;
    };
    return (
      testWindow.__BUZZ_E2E_SIGNED_EVENTS__?.filter(
        (event) => event.kind === 47032,
      ).length ?? 0
    );
  });
  expect(signedAskActions).toBe(1);

  await page.getByRole("button", { name: "Retry send" }).click();
  await expect(
    page.getByRole("heading", { name: "Ask raised in its thread" }),
  ).toBeVisible();
  await expect(page.getByText(/Approve the launch outline/)).toBeVisible();
  await page.getByRole("button", { name: "Open the conversation" }).click();
  await expect(page.getByTestId("message-thread-panel")).toBeVisible();
  await expect(page.getByTestId("message-thread-panel")).toContainText(
    "Share the question that needs a decision.",
  );
  await expect(page.getByTestId("ask-card")).toContainText(
    "Approve the launch outline",
  );
  await expect(page.getByTestId("ask-card")).toHaveCount(1);
  expect(thread.rootId).toMatch(/^[0-9a-f]{64}$/);
});

test("raise an ask from a message action and keep the message thread root", async ({
  page,
}) => {
  const thread = await openAskThread(page);
  const replyRow = page
    .locator(`[data-message-id="${thread.replyId}"]`)
    .first();
  await expect(replyRow).toBeVisible();
  await replyRow.hover();
  await page.getByTestId(`more-actions-${thread.replyId}`).click();
  await page.getByTestId(`raise-ask-message-${thread.replyId}`).click();

  await expect(page).toHaveURL(
    new RegExp(`threadRootEventId=${thread.rootId}`),
  );
  await page.getByRole("button", { name: "Question" }).click();
  await page
    .getByLabel("What needs a response?")
    .fill("Choose the final concept");
  await page
    .getByLabel("Response from")
    .selectOption(TEST_IDENTITIES.alice.pubkey);
  await page.getByRole("button", { name: "Send ask" }).click();
  await expect(
    page.getByRole("heading", { name: "Ask raised in its thread" }),
  ).toBeVisible();
  await page.getByRole("button", { name: "Open the conversation" }).click();
  await expect(page.getByTestId("message-thread-panel")).toBeVisible();
  await expect(page.getByTestId("message-thread-panel")).toContainText(
    "Share the question that needs a decision.",
  );
  await expect(page.getByTestId("ask-card")).toContainText(
    "Choose the final concept",
  );
});

test("submit a typed hire proposal and retry without losing the selected scope", async ({
  page,
}) => {
  const personas = [
    {
      id: HIRE_PERSONA_ID,
      displayName: "Operations coordinator",
      systemPrompt: "Coordinate company operations.",
      isActive: true,
      runtime: "buzz-agent",
      provider: "openai",
      model: "gpt-5.5",
      companyRole: {
        job: "Coordinate team operations",
        skills: ["Planning"],
        tools: [{ name: "calendar_read", risk: "low" as const }],
        workerMenu: ["buzz-agent"],
      },
    },
  ] satisfies NonNullable<MockBridgeOptions["personas"]>;
  const thread = await openAskThread(
    page,
    ["Temporary relay write failure"],
    false,
    personas,
  );
  await page.getByTestId("raise-ask-from-composer").click();
  await page.getByRole("button", { name: "Hire proposal" }).click();
  await expect(
    page.getByRole("heading", { name: "Propose a hire" }),
  ).toBeVisible();
  await expect(page.getByLabel("Channel", { exact: true })).toHaveValue(
    thread.channelId,
  );
  await expect(page.getByLabel("Thread", { exact: true })).toHaveValue(
    thread.rootId,
  );
  await page.getByLabel("Recipient").selectOption(TEST_IDENTITIES.bob.pubkey);
  await page.getByLabel("Role pack").selectOption(HIRE_PERSONA_ID);
  await page.getByLabel("Proposed name").fill("Operations coordinator");
  await page.getByLabel("Job title").fill("Operations Coordinator");
  await page
    .getByLabel("Reason")
    .fill("The team needs support coordinating supplier work.");
  await page.getByLabel("Requested allowance, USD").fill("12.50");
  await page.getByLabel("Allowance period").selectOption("week");
  await expect(page.getByLabel("Recipient")).toHaveValue(
    TEST_IDENTITIES.bob.pubkey,
  );
  await page.getByRole("button", { name: "Review proposal" }).click();
  await expect(
    page.getByRole("heading", { name: "Review hire proposal" }),
  ).toBeVisible();
  await expect(page.getByText("#general / Launch discussion")).toBeVisible();
  await page.getByRole("button", { name: "Submit proposal" }).click();

  await expect(page.getByRole("alert")).toContainText(
    "Temporary relay write failure",
  );
  await expect(page.getByText("USD 12.50 / week")).toBeVisible();
  const signedAskActions = await page.evaluate(() => {
    const testWindow = window as Window & {
      __BUZZ_E2E_SIGNED_EVENTS__?: Array<{ kind: number }>;
    };
    return (
      testWindow.__BUZZ_E2E_SIGNED_EVENTS__?.filter(
        (event) => event.kind === 47032,
      ).length ?? 0
    );
  });
  expect(signedAskActions).toBe(1);

  await page.getByRole("button", { name: "Retry send" }).click();
  await expect(
    page.getByRole("heading", { name: "Proposal raised" }),
  ).toBeVisible();
  await expect(
    page.getByText("No position or agent has been created."),
  ).toBeVisible();
  await page.getByRole("button", { name: "View proposal" }).click();
  await expect(page.getByTestId("message-thread-panel")).toBeVisible();
  await expect(page.getByTestId("ask-card")).toContainText(
    "The team needs support coordinating supplier work.",
  );
  await expect(page.getByTestId("ask-card")).toHaveAttribute(
    "data-ask-variant",
    "hire",
  );
  expect(thread.rootId).toMatch(/^[0-9a-f]{64}$/);
});
