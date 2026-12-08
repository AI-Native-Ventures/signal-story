import { expect } from "@playwright/test";
import { bytesToHex } from "@noble/hashes/utils.js";
import { generateSecretKey, getPublicKey } from "nostr-tools/pure";

import { waitForAnimations } from "../helpers/animations";
import { TEST_IDENTITIES } from "../helpers/bridge";
import type {
  MockCompanyFunctionHead,
  MockNumbers,
  MockWorkerRun,
} from "../../src/testing/e2eBridge";
import {
  makeCofounderNumbersFixture,
  PROPOSED_COFOUNDER_GOAL_ID,
} from "../../src/testing/cofounderNumbersFixtures";

export { PROPOSED_COFOUNDER_GOAL_ID };

export const OWNER_PUBKEY = "deadbeef".repeat(8);
export const AYA_PUBKEY = TEST_IDENTITIES.alice.pubkey;
export const SCOUT_PUBKEY = TEST_IDENTITIES.bob.pubkey;
export const WORKER_ID = "11111111-1111-4111-8111-111111111111";
export const MAP_CHANNEL_ID = "e2e-company-map-whatsapp";

export function numbersFixture(includeProposal = false): MockNumbers {
  return makeCofounderNumbersFixture({
    ownerPubkey: OWNER_PUBKEY,
    scoutPubkey: SCOUT_PUBKEY,
    salesLeadPubkey: AYA_PUBKEY,
    includeProposal,
  });
}

export const EMPTY_APPROVAL_SWITCHES = {
  approveEveryHire: false,
  approvePlaybookChanges: false,
  approveEveryDiscoveryCampaign: false,
};

export function functionHead(
  functionId: MockCompanyFunctionHead["function"],
  state: MockCompanyFunctionHead["state"],
  leadPubkey?: string,
): MockCompanyFunctionHead {
  return { function: functionId, state, leadPubkey: leadPubkey ?? null };
}

export function workerRun(
  overrides: Partial<MockWorkerRun> = {},
): MockWorkerRun {
  const now = Math.floor(Date.now() / 1000);
  const run: MockWorkerRun = {
    workerId: WORKER_ID,
    parentPubkey: AYA_PUBKEY,
    label: "Research: Linden guesthouses",
    model: "gemini-flash",
    status: "done",
    startedAt: now - 120,
    deadlineAt: now + 480,
    finishedAt: now - 20,
    inputTokens: 240,
    outputTokens: 510,
    costUsd: 0.06,
    outputText: "Three guesthouses match the brief.",
    ...overrides,
  };
  if (run.status !== "running") return run;
  return {
    workerId: run.workerId,
    parentPubkey: run.parentPubkey,
    label: run.label,
    model: run.model,
    status: run.status,
    startedAt: run.startedAt,
    deadlineAt: run.deadlineAt,
    inputTokens: run.inputTokens,
    outputTokens: run.outputTokens,
  };
}

export function fixture({
  role = "owner",
  enabled = true,
  includeAya = true,
  includeScout = false,
  identity,
  numbers = numbersFixture(),
  functionHeads = [
    functionHead("sales", "filled", AYA_PUBKEY),
    functionHead("operations", "covered_by_scout"),
  ],
  workerRuns = [],
}: {
  role?: "owner" | "admin" | "member";
  enabled?: boolean;
  includeAya?: boolean;
  includeScout?: boolean;
  identity?: (typeof TEST_IDENTITIES)[keyof typeof TEST_IDENTITIES];
  numbers?: MockNumbers;
  functionHeads?: MockCompanyFunctionHead[];
  workerRuns?: MockWorkerRun[];
} = {}) {
  const relaySecret = generateSecretKey();
  const ownerPubkey = identity?.pubkey ?? OWNER_PUBKEY;
  return {
    relaySelf: getPublicKey(relaySecret),
    companyHireRelayPrivateKeyHex: bytesToHex(relaySecret),
    companyMemberRelayPrivateKeyHex: bytesToHex(relaySecret),
    relayRole: role,
    relayRequiresMembership: true,
    relayMembers: [
      { pubkey: ownerPubkey, role },
      ...(includeAya ? [{ pubkey: AYA_PUBKEY, role: "member" as const }] : []),
      ...(includeScout
        ? [{ pubkey: SCOUT_PUBKEY, role: "member" as const }]
        : []),
    ],
    cofounderSettings: {
      enabled,
      moneyPreference: "cheapest_first" as const,
      approvalSwitches: EMPTY_APPROVAL_SWITCHES,
    },
    companyNumbers: numbers,
    companyFunctionHeads: functionHeads,
    companyWorkerRuns: workerRuns,
    searchProfiles: [
      { pubkey: ownerPubkey, displayName: "Lerato Molefe", isAgent: false },
      ...(includeAya
        ? [{ pubkey: AYA_PUBKEY, displayName: "Aya", isAgent: true }]
        : []),
      ...(includeScout
        ? [{ pubkey: SCOUT_PUBKEY, displayName: "Scout", isAgent: true }]
        : []),
    ],
    relayAgents: [
      ...(includeAya
        ? [
            {
              pubkey: AYA_PUBKEY,
              ownerPubkey,
              name: "Aya",
              agentType: "agent",
              status: "online" as const,
            },
          ]
        : []),
      ...(includeScout
        ? [
            {
              pubkey: SCOUT_PUBKEY,
              ownerPubkey,
              name: "Scout",
              agentType: "agent",
              status: "online" as const,
            },
          ]
        : []),
    ],
    managedAgents: [
      ...(includeAya
        ? [
            {
              pubkey: AYA_PUBKEY,
              name: "Aya",
              avatarRole: "Sales",
              status: "running" as const,
              channelNames: ["general"],
            },
          ]
        : []),
      ...(includeScout
        ? [
            {
              pubkey: SCOUT_PUBKEY,
              name: "Scout",
              status: "running" as const,
              channelNames: ["general"],
            },
          ]
        : []),
    ],
  };
}

export async function selectMapPart(
  page: import("@playwright/test").Page,
  functionId: "sales" | "operations" | "customer_success" | "finance" | "brand",
  name: string,
) {
  await page.getByTestId(`cofounder-map-${functionId}`).click();
  await expect(page.getByTestId("cofounder-map-part-card")).toContainText(name);
  await page.mouse.move(0, 0);
  await waitForAnimations(page);
}

export async function openMapPart(
  page: import("@playwright/test").Page,
  functionId: "sales" | "operations" | "customer_success" | "finance" | "brand",
  name: string,
) {
  await selectMapPart(page, functionId, name);
  await page.getByRole("link", { name: `Open ${name}`, exact: true }).click();
}

export async function seedCofounderTheme(
  page: import("@playwright/test").Page,
  theme: "light" | "dark",
) {
  await page.addInitScript(
    ({ name, pubkey, relayUrl }) => {
      // The profile is intentionally persistent for browser locking. Clear
      // every theme record so its newer outbox revision cannot override the
      // proof's requested theme from an earlier test.
      for (const key of Object.keys(localStorage)) {
        if (
          key === "buzz-theme-cache" ||
          key.startsWith("colony.appearance.v1:") ||
          key.startsWith("buzz-community-theme.v1:") ||
          key.startsWith("buzz-community-theme-outbox.v1:") ||
          key.startsWith("buzz-community-theme-migrated.v1:")
        ) {
          localStorage.removeItem(key);
        }
      }
      const preference = {
        version: 1,
        theme: name,
        accent: "#5B45BE",
        followSystem: false,
      };
      localStorage.setItem("buzz-theme", name);
      localStorage.setItem("buzz-follow-system", "false");
      localStorage.setItem("buzz-accent-color", "#5B45BE");
      localStorage.setItem(
        `buzz-community-theme.v1:${pubkey}:${encodeURIComponent(relayUrl)}`,
        JSON.stringify(preference),
      );
    },
    {
      name: theme === "dark" ? "buzz-dark" : "buzz",
      pubkey: OWNER_PUBKEY,
      relayUrl: "ws://localhost:3000",
    },
  );
}

export async function seedCompanyMapBusiness(
  page: import("@playwright/test").Page,
) {
  await page.addInitScript((logoUrl) => {
    const communityId = "e2e-default-community";
    const communities = JSON.parse(
      window.localStorage.getItem("buzz-communities") ?? "[]",
    ) as Array<Record<string, unknown>>;
    window.localStorage.setItem(
      "buzz-communities",
      JSON.stringify(
        communities.map((community) =>
          community.id === communityId
            ? { ...community, name: "Horizon Labs" }
            : community,
        ),
      ),
    );
    window.localStorage.setItem(
      `colony-business-profile.v1:${communityId}`,
      JSON.stringify({
        name: "Horizon Labs",
        website: "https://horizonlabs.test",
        description: "",
        logoDataUrl: null,
        logoUrl,
      }),
    );
  }, "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 120 120'%3E%3Crect width='120' height='120' rx='28' fill='%2324212a'/%3E%3Cpath d='M31 65c13-28 33-28 57-8' fill='none' stroke='%23f2ca72' stroke-linecap='round' stroke-width='12'/%3E%3Ccircle cx='84' cy='38' r='9' fill='%23e989b4'/%3E%3C/svg%3E");
}

/** Makes the shared Needs you summary settle without adding a money approval. */
export async function seedCompanyMapMoneyRails(
  page: import("@playwright/test").Page,
) {
  await page.addInitScript(() => {
    const listeners = new Set<() => void>();
    const snapshot = {
      paymentLinks: [],
      connections: [],
      availability: "ready" as const,
      errorMessage: null,
    };
    const testWindow = window as Window & {
      __BUZZ_E2E_MONEY_RAILS__?: {
        getSnapshot: () => {
          paymentLinks: [];
          connections: [];
          availability: "ready";
          errorMessage: null;
        };
        subscribe: (listener: () => void) => () => void;
        execute: () => Promise<undefined>;
      };
    };
    testWindow.__BUZZ_E2E_MONEY_RAILS__ = {
      getSnapshot: () => snapshot,
      subscribe: (listener) => {
        listeners.add(listener);
        return () => listeners.delete(listener);
      },
      execute: async () => undefined,
    };
  });
}

export async function seedCompanyMapWhatsApp(
  page: import("@playwright/test").Page,
  outreachChannelId: string | null,
  includeCallRequest = true,
  connected = true,
  /** Sending is held by Meta's RED quality rating, as on a real busy desk. */
  qualityStop = false,
) {
  await page.addInitScript(
    ({
      channelId,
      connected,
      includeCallRequest,
      qualityStop,
    }: {
      channelId: string | null;
      connected: boolean;
      includeCallRequest: boolean;
      qualityStop: boolean;
    }) => {
      const testWindow = window as Window & {
        __BUZZ_E2E_WHATSAPP__?: (request: {
          action: "post" | "command";
          path?: string;
          body?: Record<string, unknown>;
        }) => Promise<unknown>;
      };
      testWindow.__BUZZ_E2E_WHATSAPP__ = async (request) => {
        if (
          request.action === "post" &&
          request.path === "/api/whatsapp/query" &&
          request.body?.what === "status"
        ) {
          return {
            connected,
            connectionId: "e2e-company-map-whatsapp",
            displayPhoneNumber: "+27 61 534 0627",
            verifiedName: "Horizon Labs",
            quality: "GREEN",
            phoneStatus: "CONNECTED",
            dailyNewChatCap: 30,
            newChatsSentToday: 0,
            sendingPaused: qualityStop,
            pauseReason: qualityStop
              ? "Quality rating is RED. Sending stopped."
              : null,
            issues: [],
            outreachChannelId: channelId,
            templatesSyncedAt: null,
            templates: [],
            webhookUrl: null,
            ...(qualityStop
              ? {
                  sendHealth: {
                    code: "quality_red",
                    message:
                      "Meta's rating follows how people reacted to your messages over the last 7 days. Blocks and reports lower it.",
                    banner:
                      "WhatsApp is not sending. Meta rates this number's quality as low (RED). Nothing was lost: 263 messages are waiting. Sending starts again by itself when the rating improves.",
                    fixSteps: [
                      "Open WhatsApp Manager, then Phone numbers, to see the rating.",
                      "The rating is checked regularly, and this stop lifts by itself when it leaves RED.",
                    ],
                    fixUrl:
                      "https://business.facebook.com/latest/whatsapp_manager/phone_numbers",
                    at: null,
                    paused: true,
                    resumeRequestedAt: null,
                    waitingCount: 0,
                  },
                  healthSummary: { notDeliveredByMeta: 31 },
                }
              : {}),
          };
        }
        if (
          request.action === "post" &&
          request.path === "/api/whatsapp/query" &&
          request.body?.what === "designers"
        ) {
          const pubkeys = new Set<string>();
          const communityId =
            window.localStorage.getItem("buzz-active-community-id") ??
            "default";
          const membershipKey = `buzz-e2e-channel-members-v1:${encodeURIComponent(communityId)}:${channelId}`;
          const storedMembers = JSON.parse(
            window.localStorage.getItem(membershipKey) ?? "[]",
          ) as Array<{ pubkey?: unknown }>;
          for (const member of storedMembers) {
            if (typeof member.pubkey === "string") pubkeys.add(member.pubkey);
          }
          const commands =
            (
              window as Window & {
                __BUZZ_E2E_COMMAND_LOG__?: Array<{
                  command: string;
                  payload: unknown;
                }>;
              }
            ).__BUZZ_E2E_COMMAND_LOG__ ?? [];
          for (const entry of commands) {
            if (entry.command !== "add_channel_members" || !entry.payload) {
              continue;
            }
            const payload = entry.payload as {
              channelId?: unknown;
              pubkeys?: unknown;
            };
            if (
              payload.channelId === channelId &&
              Array.isArray(payload.pubkeys)
            ) {
              for (const pubkey of payload.pubkeys) {
                if (typeof pubkey === "string") pubkeys.add(pubkey);
              }
            }
          }
          return { designers: [...pubkeys].map((pubkey) => ({ pubkey })) };
        }
        if (
          request.action === "post" &&
          request.path === "/api/whatsapp/query" &&
          request.body?.what === "contacts"
        ) {
          return {
            contacts: includeCallRequest
              ? [
                  {
                    waId: "27123456789",
                    e164: "+27212345678",
                    stage: "wants_call",
                    windowOpen: false,
                    optedOut: false,
                    paused: false,
                    unanswered: false,
                  },
                ]
              : [],
          };
        }
        if (
          request.action === "post" &&
          request.path === "/api/whatsapp/query" &&
          request.body?.what === "batches"
        ) {
          return { batches: [] };
        }
        if (
          request.action === "post" &&
          request.path === "/api/whatsapp/query" &&
          request.body?.what === "thread"
        ) {
          return {
            contact: {
              waId: "27123456789",
              e164: "+27212345678",
              displayName: "Thandeka",
              profileName: "Thandeka",
              businessName: "Plane Tree Guesthouse",
              website: null,
              label: null,
              leadId: null,
              ownerPubkey: null,
              threadRootEventId: null,
              lastInboundAt: "2026-11-19T08:30:00.000Z",
              lastContactedAt: null,
              lastOutboundState: null,
              lastFailureSummary: null,
              deliveryFailure: null,
              lastReplyAt: "2026-11-19T08:30:00.000Z",
              stage: "wants_call",
              stageSetBy: null,
              stageChangedAt: "2026-11-19T08:30:00.000Z",
              queuedFrom: null,
              outreachStatus: null,
              hasSentOutbound: false,
              windowOpen: false,
              windowClosesAt: null,
              optedOut: false,
              paused: false,
              pauseReason: null,
              unanswered: false,
              awaitingApproval: false,
              businessOutreachStopped: false,
              businessStopReason: null,
            },
            messages: [
              {
                id: "e2e-company-map-whatsapp-message",
                waId: "27123456789",
                direction: "in",
                kind: "text",
                text: "Good morning. Can we talk on Tuesday?",
                templateName: null,
                state: "received",
                errorCode: null,
                errorText: null,
                failureSummary: null,
                retryScope: null,
                canRetry: false,
                canRetryLater: false,
                eventId: null,
                senderPubkey: null,
                createdAt: "2026-11-19T08:30:00.000Z",
              },
            ],
          };
        }
        return {};
      };
    },
    {
      channelId: outreachChannelId,
      connected,
      includeCallRequest,
      qualityStop,
    },
  );
}
