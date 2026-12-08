import { bytesToHex } from "@noble/hashes/utils.js";
import { expect, test, type Page } from "@playwright/test";
import { generateSecretKey, getPublicKey } from "nostr-tools/pure";

import {
  REFERENCE_AGENTS,
  REFERENCE_CHANNEL_IDS,
} from "../../src/testing/e2eReferenceWorkspace";
import { installMockBridge, TEST_IDENTITIES } from "../helpers/bridge";

const SCOUT = REFERENCE_AGENTS.scout.pubkey;
const OWNER = TEST_IDENTITIES.tyler.pubkey;
const MODEL = "deepseek/deepseek-v4.1-flash";

type TestWindow = Window & {
  __BUZZ_E2E_EMIT_TAURI_EVENT__?: (
    event: string,
    payload: unknown,
  ) => Promise<void>;
};

async function openScout(page: Page) {
  const relaySecret = generateSecretKey();
  await installMockBridge(
    page,
    {
      relaySelf: getPublicKey(relaySecret),
      companyMemberRelayPrivateKeyHex: bytesToHex(relaySecret),
      referenceWorkspace: true,
      colony3Sidebar: true,
      cloudCapabilities: {
        enabled: true,
        allowed: true,
        maxPerAccount: 2,
        models: [MODEL],
        defaultModel: MODEL,
      },
      agentPlacements: [
        {
          agent: SCOUT,
          owner: OWNER,
          home: "cloud",
          generation: 3,
          cloudReady: true,
          status: "asleep",
          cloudModel: MODEL,
        },
      ],
      managedAgents: [
        {
          pubkey: SCOUT,
          name: "Scout",
          runtime: "buzz-agent",
          status: "stopped",
          channelIds: [REFERENCE_CHANNEL_IDS.scoutDm],
        },
      ],
    },
    { identity: TEST_IDENTITIES.tyler },
  );
}

async function openDm(page: Page) {
  await openScout(page);
  await page.goto(`/#/channels/${REFERENCE_CHANNEL_IDS.scoutDm}`);
  await expect(page.getByTestId("chat-header")).toBeVisible();
}

async function emitScout(
  page: Page,
  input: { content: string; extraTags: string[][]; createdAt: number },
) {
  await page.evaluate(
    ({ pubkey, ...message }) =>
      (
        window as Window & {
          __BUZZ_E2E_EMIT_MOCK_MESSAGE__?: (input: {
            channelName: string;
            content: string;
            pubkey: string;
            extraTags: string[][];
            createdAt: number;
          }) => unknown;
        }
      ).__BUZZ_E2E_EMIT_MOCK_MESSAGE__?.({
        channelName: "Scout",
        pubkey,
        ...message,
      }),
    { pubkey: SCOUT, ...input },
  );
}

async function waitForScoutDmSubscription(page: Page) {
  await expect
    .poll(() =>
      page.evaluate(
        () =>
          (
            window as Window & {
              __BUZZ_E2E_HAS_MOCK_LIVE_SUBSCRIPTION__?: (input: {
                channelName: string;
              }) => boolean;
            }
          ).__BUZZ_E2E_HAS_MOCK_LIVE_SUBSCRIPTION__?.({
            channelName: "Scout",
          }) ?? false,
      ),
    )
    .toBe(true);
}

test.describe("A cloud agent does not borrow this Mac", () => {
  test("a cloud agent's profile shows the This Mac / Cloud switch and no lending row", async ({
    page,
  }) => {
    await openScout(page);
    await page.goto(`/#/agents?agent=${SCOUT}`);
    await expect(page.getByTestId("agent-profile-content")).toBeVisible();
    const settings = page.getByTestId("agent-home-settings");
    await expect(settings).toBeVisible();
    await expect(settings).toContainText("This Mac");
    await expect(settings).toContainText("Cloud");
    await expect(page.getByTestId("mac-hands-row")).toHaveCount(0);
    await expect(page.getByText("Use this Mac when it's on")).toHaveCount(0);
  });

  test("a reply shows its cloud step chips", async ({ page }) => {
    await openDm(page);
    await waitForScoutDmSubscription(page);
    await emitScout(page, {
      content: "Here is the proposal.",
      createdAt: Math.floor(Date.now() / 1000) - 10,
      extraTags: [
        ["colony_step", "Ran pdflatex proposal.tex", "cloud"],
        ["colony_step", "Edited notes.md", "cloud"],
        ["colony_steps_more", "2"],
      ],
    });
    const chips = page.getByTestId("step-chip");
    await expect(chips).toHaveCount(2);
    await expect(chips.nth(0)).toContainText("Ran pdflatex proposal.tex");
    await expect(chips.nth(0)).toContainText("in the cloud");
    await expect(chips.nth(0)).toHaveAttribute("data-where", "cloud");
    await expect(chips.nth(1)).toContainText("Edited notes.md");
    await expect(page.getByTestId("step-chips")).toContainText("+2 more");
    await expect(page.getByText("Here is the proposal.")).toBeVisible();
  });

  test("a step chip from the scrapped Mac lending is not drawn", async ({
    page,
  }) => {
    await openDm(page);
    await waitForScoutDmSubscription(page);
    await emitScout(page, {
      content: "An older reply.",
      createdAt: Math.floor(Date.now() / 1000) - 10,
      extraTags: [["colony_step", "Read Acme.docx", "mac"]],
    });
    await expect(page.getByText("An older reply.")).toBeVisible();
    await expect(page.getByTestId("step-chip")).toHaveCount(0);
  });

  test("no Scout is using this Mac banner, and no Needs your Mac card", async ({
    page,
  }) => {
    await openDm(page);
    await waitForScoutDmSubscription(page);
    await page.waitForFunction(
      () =>
        typeof (window as TestWindow).__BUZZ_E2E_EMIT_TAURI_EVENT__ ===
        "function",
    );
    await page.evaluate(() =>
      (window as TestWindow).__BUZZ_E2E_EMIT_TAURI_EVENT__?.(
        "mac-hands://call-started",
        { agent: "c".repeat(64), tool: "shell", summary: "Looking" },
      ),
    );
    await emitScout(page, {
      content: "I need your Mac for this.",
      createdAt: Math.floor(Date.now() / 1000) - 10,
      extraTags: [
        ["colony_notice", "needsMac"],
        ["mac_wait", "w1"],
      ],
    });
    await expect(page.getByText("I need your Mac for this.")).toBeVisible();
    await expect(page.getByTestId("mac-hands-banner")).toHaveCount(0);
    await expect(page.getByText("Needs your Mac")).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Notify me" })).toHaveCount(
      0,
    );
    await expect(page.getByRole("button", { name: "Cancel" })).toHaveCount(0);
  });
});
