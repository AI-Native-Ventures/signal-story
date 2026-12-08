import { expect, test, type Page } from "@playwright/test";
import { bytesToHex } from "@noble/hashes/utils.js";
import { getPublicKey } from "nostr-tools/pure";
import { nip19 } from "nostr-tools";
import { mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { isAbsolute, relative, resolve } from "node:path";

import { waitForAnimations } from "../helpers/animations";
import {
  installRelayBridge,
  type RelayBridgeIdentity,
} from "../helpers/bridge";
import { openSettings } from "../helpers/settings";

type CanaryAccount = {
  nsec: string;
  host: string;
  channel: string;
  rootId: string;
  pubkey?: string;
};

type CanaryIdentity = RelayBridgeIdentity & { pubkey: string };

const ACCOUNT_FILE = process.env.BUZZ_E2E_CANARY_ACCOUNT_FILE ?? "";
const MANAGED_AGENT_FILE = process.env.BUZZ_E2E_CANARY_AGENT_FILE ?? "";
const ARTIFACT_DIR = process.env.BUZZ_E2E_CANARY_ARTIFACT_DIR ?? "";
const AUTH_SUCCESS_KEY = "__BUZZ_E2E_NIP42_AUTH_SUCCESS_COUNT__";

let account: CanaryAccount;
let identity: CanaryIdentity;
let managedAgentPubkey = "";
let relayHttpUrl: string;
let relayWsUrl: string;
let relaySelf: string;
let communityId: string;
let diagnosticsFileName = "canary-diagnostics";
let diagnostics: string[] = [];
const pendingByPage = new WeakMap<
  Page,
  Map<
    object,
    { startedAt: number; endpoint: string; method: string; reported: boolean }
  >
>();

function redactPath(rawPath: string) {
  return rawPath
    .split("/")
    .map((segment) =>
      /^(?:[0-9a-f]{32,}|[0-9a-f-]{36}|nsec1|npub1)/i.test(segment)
        ? "[redacted]"
        : segment,
    )
    .join("/");
}

function redactDiagnosticText(value: string) {
  return value
    .replace(/\bnsec1[0-9a-z]+/gi, "[REDACTED_NSEC]")
    .replace(/\bnpub1[0-9a-z]+/gi, "[REDACTED_NPUB]")
    .replace(/\b[0-9a-f]{64}\b/gi, "[REDACTED_HEX64]")
    .replace(/\bBearer\s+\S+/gi, "Bearer [REDACTED]")
    .replace(
      /([?&](?:token|auth|key|signature|secret|code)=)[^&\s]+/gi,
      "$1[REDACTED]",
    )
    .replace(
      /(?<![A-Za-z0-9_-])[A-Za-z0-9_-]{48,}(?![A-Za-z0-9_-])/g,
      "[REDACTED_TOKEN_LIKE_VALUE]",
    )
    .replace(
      /\beyJ[a-zA-Z0-9_-]{16,}\.[a-zA-Z0-9_-]{8,}\.[a-zA-Z0-9_-]{8,}\b/g,
      "[REDACTED_JWT]",
    );
}

function safeEndpoint(rawUrl: string) {
  try {
    const url = new URL(rawUrl);
    return `${url.origin}${redactPath(url.pathname)}`;
  } catch {
    return "[unparsed endpoint]";
  }
}

function pendingRequestsForPage(page: Page) {
  return pendingByPage.get(page)?.values() ?? [];
}

function redactDiagnosticValue(value: unknown, fieldName = ""): unknown {
  if (
    /private.*key|nsec|secret|password|token|signature|pubkey|challenge/i.test(
      fieldName,
    )
  ) {
    return "[REDACTED]";
  }
  if (fieldName === "content") return "[REDACTED_EVENT_CONTENT]";
  if (Array.isArray(value)) {
    return value.map((item) => redactDiagnosticValue(item));
  }
  if (typeof value === "string") return redactDiagnosticText(value);
  if (value !== null && typeof value === "object") {
    return Object.fromEntries(
      Object.entries(value).map(([key, child]) => [
        key,
        redactDiagnosticValue(child, key),
      ]),
    );
  }
  return value;
}

function captureCanaryDiagnostics(page: Page, label: string) {
  const pendingRequests = new Map<
    object,
    { startedAt: number; endpoint: string; method: string; reported: boolean }
  >();
  pendingByPage.set(page, pendingRequests);
  const record = (entry: Record<string, unknown>) => {
    let route = "unknown";
    try {
      const url = new URL(page.url());
      const routePath = url.hash.startsWith("#/")
        ? redactPath(url.hash.slice(1).split("?")[0])
        : redactPath(url.pathname);
      route = `${url.origin}${routePath}`;
    } catch {
      // Keep the diagnostic useful without writing a full URL.
    }
    diagnostics.push(
      JSON.stringify({ at: new Date().toISOString(), label, route, ...entry }),
    );
  };

  page.on("console", (message) => {
    if (message.type() === "error") {
      record({
        type: "console-error",
        message: redactDiagnosticText(message.text()),
      });
    }
  });
  page.on("pageerror", (error) => {
    record({
      type: "page-error",
      message: redactDiagnosticText(error.message),
    });
  });
  page.on("request", (request) => {
    pendingRequests.set(request, {
      startedAt: Date.now(),
      endpoint: safeEndpoint(request.url()),
      method: request.method(),
      reported: false,
    });
  });
  page.on("requestfinished", (request) => pendingRequests.delete(request));
  page.on("requestfailed", (request) => {
    pendingRequests.delete(request);
    const error = request.failure()?.errorText ?? "unknown";
    record({
      type: error === "net::ERR_ABORTED" ? "request-aborted" : "request-failed",
      method: request.method(),
      endpoint: safeEndpoint(request.url()),
      error: redactDiagnosticText(error),
    });
  });
  page.on("response", (response) => {
    if (response.status() >= 400) {
      record({
        type: "http-error",
        status: response.status(),
        method: response.request().method(),
        endpoint: safeEndpoint(response.url()),
      });
    }
  });
  page.on("websocket", (socket) => {
    let address = "unknown";
    try {
      const url = new URL(socket.url());
      address = `${url.protocol}//${url.host}${url.pathname}`;
    } catch {
      // Keep the diagnostic usable without ever writing an unparsed URL.
    }

    const captureFrame = (direction: "sent" | "received", payload: unknown) => {
      if (typeof payload !== "string") {
        const byteLength =
          payload !== null && typeof payload === "object" && "length" in payload
            ? Number(payload.length)
            : 0;
        record({
          type: "websocket-frame",
          address,
          direction,
          frame: `[binary frame, ${byteLength} bytes]`,
        });
        return;
      }

      let frame: unknown;
      try {
        frame = JSON.parse(payload);
      } catch {
        record({
          type: "websocket-frame",
          address,
          direction,
          frame: redactDiagnosticText(payload),
        });
        return;
      }
      if (Array.isArray(frame) && frame[0] === "AUTH") {
        record({
          type: "websocket-frame",
          address,
          direction,
          frame: ["AUTH", "[REDACTED_AUTH_EVENT_OR_CHALLENGE]"],
        });
        return;
      }
      record({
        type: "websocket-frame",
        address,
        direction,
        frame: redactDiagnosticValue(frame),
      });
    };

    socket.on("framesent", ({ payload }) => captureFrame("sent", payload));
    socket.on("framereceived", ({ payload }) =>
      captureFrame("received", payload),
    );
  });
}

async function assertAskCardsSettle(page: Page) {
  const loadingCards = page.getByTestId("ask-card-loading");
  if ((await loadingCards.count()) > 0) {
    await expect
      .poll(
        () =>
          page.evaluate(
            () =>
              [
                ...document.querySelectorAll(
                  '[data-testid="ask-card-loading"]',
                ),
              ].filter((element) => {
                const bounds = element.getBoundingClientRect();
                return (
                  bounds.bottom >= -320 &&
                  bounds.top <= window.innerHeight + 320
                );
              }).length,
          ),
        { timeout: 35_000 },
      )
      .toBe(0);
  }
  const errorCards = page.getByTestId("ask-card-error");
  const errorCount = await errorCards.count();
  const retryCount = await errorCards
    .getByRole("button", { name: "Try again" })
    .count();
  expect(retryCount).toBeGreaterThanOrEqual(errorCount);
  const state = await page.evaluate(() => ({
    cards: document.querySelectorAll(".colony-ask-card").length,
    loadingCards: document.querySelectorAll('[data-testid="ask-card-loading"]')
      .length,
    errorCards: document.querySelectorAll('[data-testid="ask-card-error"]')
      .length,
    loadedCards: document.querySelectorAll('[data-testid="ask-card"]').length,
    latestAskStatusText: [
      ...document.querySelectorAll('[role="status"]'),
    ].filter((element) =>
      (element.textContent ?? "").includes("Loading the latest ask"),
    ).length,
    offscreenLoadingCards: [
      ...document.querySelectorAll('[data-testid="ask-card-loading"]'),
    ].filter((element) => {
      const bounds = element.getBoundingClientRect();
      return bounds.bottom < -320 || bounds.top > window.innerHeight + 320;
    }).length,
  }));
  console.log("CANARY_THREAD_ASK_CARD_STATE", JSON.stringify(state));
}

function readAccount(): { account: CanaryAccount; identity: CanaryIdentity } {
  const mode = statSync(ACCOUNT_FILE).mode & 0o777;
  if (mode !== 0o600) {
    throw new Error("The canary account file must have mode 0600.");
  }

  let parsed: CanaryAccount;
  try {
    parsed = JSON.parse(readFileSync(ACCOUNT_FILE, "utf8")) as CanaryAccount;
  } catch {
    throw new Error("The canary account file is not valid JSON.");
  }

  if (
    typeof parsed.nsec !== "string" ||
    typeof parsed.host !== "string" ||
    typeof parsed.channel !== "string" ||
    typeof parsed.rootId !== "string"
  ) {
    throw new Error("The canary account file is missing required fields.");
  }

  const communityUrl = new URL(`https://${parsed.host}`);
  if (
    communityUrl.protocol !== "https:" ||
    !communityUrl.hostname.endsWith(".canary.colony.ainative.ventures") ||
    communityUrl.hostname === "relay-canary.colony.ainative.ventures" ||
    communityUrl.pathname !== "/"
  ) {
    throw new Error("The canary account must target a canary community host.");
  }

  let secretKey: Uint8Array;
  try {
    const decoded = nip19.decode(parsed.nsec);
    if (decoded.type !== "nsec") throw new Error("invalid key type");
    secretKey = decoded.data;
  } catch {
    throw new Error("The canary account signing key is invalid.");
  }

  const pubkey = getPublicKey(secretKey);
  if (parsed.pubkey && parsed.pubkey.toLowerCase() !== pubkey.toLowerCase()) {
    throw new Error("The canary account public key does not match its signer.");
  }

  return {
    account: parsed,
    identity: {
      privateKey: bytesToHex(secretKey),
      pubkey,
      username: "Canary owner",
    },
  };
}

function readManagedAgentPubkey() {
  if (!MANAGED_AGENT_FILE) return "";
  if ((statSync(MANAGED_AGENT_FILE).mode & 0o777) !== 0o600) {
    throw new Error("The managed canary agent file must have mode 0600.");
  }
  let parsed: { agentPubkey?: unknown };
  try {
    parsed = JSON.parse(readFileSync(MANAGED_AGENT_FILE, "utf8")) as {
      agentPubkey?: unknown;
    };
  } catch {
    throw new Error("The managed canary agent file is not valid JSON.");
  }
  if (
    typeof parsed.agentPubkey !== "string" ||
    !/^[0-9a-f]{64}$/i.test(parsed.agentPubkey)
  ) {
    throw new Error("The managed canary agent file has no valid public key.");
  }
  return parsed.agentPubkey.toLowerCase();
}

async function fetchRelaySelf(url: string): Promise<string> {
  const response = await fetch(new URL("/", url), {
    headers: { Accept: "application/nostr+json" },
  });
  if (!response.ok) throw new Error("The canary relay NIP-11 request failed.");
  const info: unknown = await response.json();
  if (
    info === null ||
    typeof info !== "object" ||
    typeof (info as { self?: unknown }).self !== "string"
  ) {
    throw new Error(
      "The canary relay does not advertise its signing identity.",
    );
  }
  return (info as { self: string }).self;
}

async function installCanaryPage(page: Page) {
  await page.addInitScript(
    ({ host, relayUrl, pubkey, activeCommunityId }) => {
      window.localStorage.setItem(
        "buzz-communities",
        JSON.stringify([
          {
            id: activeCommunityId,
            name: host.split(".")[0],
            relayUrl,
            pubkey,
            addedAt: new Date().toISOString(),
          },
        ]),
      );
      window.localStorage.setItem(
        "buzz-active-community-id",
        activeCommunityId,
      );
    },
    {
      host: account.host,
      relayUrl: relayWsUrl,
      pubkey: identity.pubkey,
      activeCommunityId: communityId,
    },
  );
  await installRelayBridge(page, "tyler", {
    relayHttpUrl,
    relaySelf,
    relayRequiresMembership: true,
    skipCommunitySeed: true,
    identity,
    relayAuthMode: "nip42",
  });
  await page.setViewportSize({ width: 1440, height: 900 });
}

async function capture(page: Page, name: string) {
  for (const theme of ["light", "dark"] as const) {
    await page.emulateMedia({ colorScheme: theme });
    await page.waitForFunction(
      (shouldBeDark) =>
        document.documentElement.classList.contains("dark") === shouldBeDark,
      theme === "dark",
    );
    for (const viewport of [
      { width: 1440, height: 900 },
      { width: 1728, height: 1117 },
    ]) {
      await page.setViewportSize(viewport);
      await waitForAnimations(page);
      const pageMetrics = await page.evaluate(() => {
        const visibleControls = Array.from(
          document.querySelectorAll<HTMLElement>(
            'a[href], button, input, select, textarea, [role="button"], [tabindex]:not([tabindex="-1"])',
          ),
        ).filter(
          (element) =>
            element.getClientRects().length > 0 &&
            !element.hasAttribute("disabled") &&
            element.getAttribute("aria-hidden") !== "true",
        );
        const isUnnamed = (element: HTMLElement) => {
          const labelledBy = element.getAttribute("aria-labelledby");
          const labelledText = labelledBy
            ? labelledBy
                .split(/\s+/)
                .map((id) => document.getElementById(id)?.textContent ?? "")
                .join(" ")
            : "";
          const nativeLabels = (
            element as HTMLElement & {
              labels?: NodeListOf<HTMLLabelElement>;
            }
          ).labels;
          const nativeLabelText = Array.from(nativeLabels ?? [])
            .map((label) => label.textContent ?? "")
            .join(" ");
          const labelText =
            element.getAttribute("aria-label") ||
            labelledText ||
            element.getAttribute("title") ||
            nativeLabelText ||
            element.closest("label")?.textContent ||
            element.textContent ||
            "";
          return !labelText.trim();
        };
        const unnamed = visibleControls.filter(isUnnamed);
        const safeAttribute = (value: string | null) =>
          value &&
          /^[A-Za-z][A-Za-z0-9_-]{0,79}$/.test(value) &&
          !/(?:[0-9a-f]{32,}|(?:npub|nsec)1)/i.test(value)
            ? value
            : undefined;
        const unnamedControls = unnamed.map((element) => {
          const ancestors: Array<{
            tag: string;
            role?: string;
            testId?: string;
            classes: string[];
          }> = [];
          let ancestor = element.parentElement;
          while (ancestor && ancestors.length < 4) {
            ancestors.push({
              tag: ancestor.tagName.toLowerCase(),
              role: safeAttribute(ancestor.getAttribute("role")),
              testId: safeAttribute(ancestor.getAttribute("data-testid")),
              classes: Array.from(ancestor.classList)
                .filter((name) => safeAttribute(name) !== undefined)
                .slice(0, 3),
            });
            ancestor = ancestor.parentElement;
          }
          return {
            tag: element.tagName.toLowerCase(),
            type: safeAttribute(element.getAttribute("type")),
            role: safeAttribute(element.getAttribute("role")),
            id: safeAttribute(element.id),
            testId: safeAttribute(element.getAttribute("data-testid")),
            hasAriaLabel: Boolean(element.getAttribute("aria-label")),
            hasLabelledBy: Boolean(element.getAttribute("aria-labelledby")),
            classes: Array.from(element.classList)
              .filter((name) => safeAttribute(name) !== undefined)
              .slice(0, 4),
            ancestors,
          };
        });
        return {
          viewportWidth: window.innerWidth,
          documentWidth: document.documentElement.scrollWidth,
          focusableCount: visibleControls.length,
          unnamedCount: unnamed.length,
          unnamedControls,
        };
      });
      if (pageMetrics.documentWidth > pageMetrics.viewportWidth + 1) {
        diagnostics.push(
          JSON.stringify({
            at: new Date().toISOString(),
            label: name,
            type: "horizontal-overflow",
            viewport: `${viewport.width}x${viewport.height}`,
            documentWidth: pageMetrics.documentWidth,
          }),
        );
      }
      if (pageMetrics.unnamedCount > 0) {
        diagnostics.push(
          JSON.stringify({
            at: new Date().toISOString(),
            label: name,
            type: "interactive-without-accessible-name",
            viewport: `${viewport.width}x${viewport.height}`,
            count: pageMetrics.unnamedCount,
            controls: pageMetrics.unnamedControls,
          }),
        );
      }
      for (const pending of pendingRequestsForPage(page)) {
        const elapsedMs = Date.now() - pending.startedAt;
        if (elapsedMs >= 15_000 && !pending.reported) {
          pending.reported = true;
          diagnostics.push(
            JSON.stringify({
              at: new Date().toISOString(),
              label: name,
              type: "request-pending-over-15s",
              method: pending.method,
              endpoint: pending.endpoint,
              elapsedMs,
            }),
          );
        }
      }
      await page.screenshot({
        path: resolve(
          ARTIFACT_DIR,
          `${name}-${viewport.width}x${viewport.height}-${theme}.png`,
        ),
      });
    }
  }
  await page.setViewportSize({ width: 1440, height: 900 });
}

/** Waits for the Needs you screen to show its rows or its empty line. */
async function waitForNeedsMeSettled(
  page: Page,
): Promise<"empty" | "list" | "loading"> {
  const read = async (): Promise<"empty" | "list" | "loading"> => {
    if ((await page.getByTestId("needs-you-row").count()) > 0) return "list";
    if ((await page.getByTestId("needs-you-empty").count()) > 0) return "empty";
    return "loading";
  };
  try {
    await expect.poll(read, { timeout: 12_000 }).toMatch(/^(empty|list)$/);
    return await read();
  } catch {
    return "loading";
  }
}

async function captureReadOnlyRoute(
  page: Page,
  findings: string[],
  label: string,
  run: () => Promise<void>,
  screenshotName: string,
) {
  try {
    await run();
  } catch (error) {
    findings.push(
      `${label}: ${error instanceof Error ? error.message : "route check failed"}`,
    );
  }
  try {
    await capture(page, screenshotName);
  } catch (error) {
    findings.push(
      `${label} screenshot: ${error instanceof Error ? error.message : "capture failed"}`,
    );
  }
}

async function inspectManagedAgent(page: Page, needsApi: string[]) {
  if (!managedAgentPubkey) {
    needsApi.push(
      "Managed agent profile requires a real authorized employee record; no managed agent fixture was supplied.",
    );
    return;
  }
  await page.goto("/#/team");
  await expect(page.getByTestId("company-team-screen")).toBeVisible();
  const managedAgentRow = page.getByTestId(
    `company-team-member-${managedAgentPubkey}`,
  );
  if ((await managedAgentRow.count()) === 0) {
    needsApi.push(
      "The managed agent identity has no real employee or position record on canary, so its profile is not reachable.",
    );
    await capture(page, "08-team-managed-agent-unavailable-no-employee-record");
    return;
  }
  await page.goto(`/#/team/detail/${managedAgentPubkey}`);
  await expect(page.getByTestId("company-team-member-profile")).toBeVisible();
  await expect(
    page.getByText("Canary QA agent", { exact: true }),
  ).toBeVisible();
  await capture(page, "08-team-managed-agent-profile");
}

test.describe("signed-in canary company UI", () => {
  test.beforeEach(({ page }, testInfo) => {
    diagnostics = [];
    diagnosticsFileName = testInfo.title
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-|-$/g, "");
    captureCanaryDiagnostics(page, "primary");
  });

  test.beforeAll(async () => {
    test.setTimeout(45_000);
    const loaded = readAccount();
    account = loaded.account;
    identity = loaded.identity;
    managedAgentPubkey = readManagedAgentPubkey();
    relayHttpUrl = `https://${account.host}`;
    relayWsUrl = relayHttpUrl.replace(/^http/, "ws");
    relaySelf = await fetchRelaySelf(relayHttpUrl);
    communityId = `canary-${account.host.split(".")[0]}`;
    const artifactPath = resolve(ARTIFACT_DIR);
    const artifactRelativePath = relative(process.cwd(), artifactPath);
    if (
      !ARTIFACT_DIR ||
      artifactRelativePath === "" ||
      (!artifactRelativePath.startsWith("..") &&
        !isAbsolute(artifactRelativePath))
    ) {
      throw new Error(
        "Canary artifacts must be configured outside the repository.",
      );
    }
    mkdirSync(ARTIFACT_DIR, { recursive: true, mode: 0o700 });
  });

  test.afterEach(() => {
    if (ARTIFACT_DIR) {
      writeFileSync(
        resolve(ARTIFACT_DIR, `${diagnosticsFileName}-diagnostics.jsonl`),
        diagnostics.length > 0 ? `${diagnostics.join("\n")}\n` : "",
        { mode: 0o600 },
      );
    }
    const failingTypes = new Set([
      "console-error",
      "page-error",
      "request-failed",
      "http-error",
      "request-pending-over-15s",
      "horizontal-overflow",
      "interactive-without-accessible-name",
    ]);
    const failures = diagnostics.flatMap((line) => {
      const entry = JSON.parse(line) as {
        type: string;
        label?: string;
        viewport?: string;
      };
      if (!failingTypes.has(entry.type)) return [];
      return [
        `${entry.type} at ${entry.label ?? "unknown"}${entry.viewport ? ` (${entry.viewport})` : ""}`,
      ];
    });
    expect(
      failures,
      `Canary diagnostics found: ${failures.join(", ")}`,
    ).toEqual([]);
  });

  test("checks the app shell, asks and team screens on the canary relay", async ({
    page,
  }) => {
    test.setTimeout(900_000);
    const authEventIds = new Set<string>();
    const relayFrameCounts = new Map<string, number>();
    const canaryFindings: string[] = [];
    const unproven: string[] = [];
    const needsApi: string[] = [];
    let acceptedAuthCount = 0;
    const observeRelaySockets = (targetPage: Page, label: string) => {
      targetPage.on("websocket", (socket) => {
        let url: URL;
        try {
          url = new URL(socket.url());
        } catch {
          return;
        }
        if (url.hostname !== account.host || url.protocol !== "wss:") return;
        const countRelayFrame = (
          direction: "sent" | "received",
          payload: unknown,
        ) => {
          if (typeof payload !== "string") return;
          try {
            const frame: unknown = JSON.parse(payload);
            if (!Array.isArray(frame) || typeof frame[0] !== "string") return;
            const type = frame[0];
            const detail =
              type === "OK" && typeof frame[2] === "boolean"
                ? `${type}:${frame[2]}`
                : type;
            const key = `${label}:${direction}:${detail}`;
            relayFrameCounts.set(key, (relayFrameCounts.get(key) ?? 0) + 1);
          } catch {
            return;
          }
        };
        socket.on("framesent", ({ payload }) => {
          countRelayFrame("sent", payload);
          if (typeof payload !== "string") return;
          try {
            const frame: unknown = JSON.parse(payload);
            if (
              Array.isArray(frame) &&
              frame[0] === "AUTH" &&
              typeof frame[1] === "object" &&
              frame[1] !== null &&
              "kind" in frame[1] &&
              frame[1].kind === 22242 &&
              frame[1].pubkey === identity.pubkey
            ) {
              authEventIds.add(String(frame[1].id));
            }
          } catch {
            return;
          }
        });
        socket.on("framereceived", ({ payload }) => {
          countRelayFrame("received", payload);
          if (typeof payload !== "string") return;
          try {
            const frame: unknown = JSON.parse(payload);
            if (
              Array.isArray(frame) &&
              frame[0] === "OK" &&
              typeof frame[1] === "string" &&
              authEventIds.has(frame[1]) &&
              frame[2] === true
            ) {
              acceptedAuthCount += 1;
            }
          } catch {
            return;
          }
        });
      });
    };
    observeRelaySockets(page, "primary");

    await installCanaryPage(page);
    await page.goto("/#/today/needs-you");
    await expect(page.getByTestId("app-sidebar")).toBeVisible();
    await expect(page.getByTestId("cofounder-needs-you-screen")).toBeVisible();
    await expect(page.getByTestId("channel-general")).toBeVisible();
    const needsMeState = await waitForNeedsMeSettled(page);
    if (needsMeState === "loading") {
      canaryFindings.push(
        `Needs you did not settle; observed state: ${needsMeState}.`,
      );
    }
    await capture(page, "01-needs-you");

    await page.goto(
      `/#/channels/${account.channel}?messageId=${account.rootId}&threadRootId=${account.rootId}`,
    );
    const askSourceRow = page
      .getByTestId("message-timeline")
      .locator(`[data-message-id="${account.rootId}"]`)
      .first();
    await expect(askSourceRow).toBeVisible();
    await askSourceRow.hover();
    await askSourceRow.getByTestId(`more-actions-${account.rootId}`).click();
    await page.getByTestId(`raise-ask-message-${account.rootId}`).click();
    await expect(
      page.getByRole("heading", { name: "Raise an ask" }),
    ).toBeVisible();
    const askRecipient = page.locator("#ask-addressee");
    await expect
      .poll(async () => {
        if (
          (await page
            .getByText("You’re the only member here", { exact: true })
            .count()) > 0
        ) {
          return "empty";
        }
        if (
          (await askRecipient.count()) > 0 &&
          (await askRecipient.isEnabled())
        ) {
          return "ready";
        }
        return "loading";
      })
      .toMatch(/^(empty|ready)$/);
    if (
      (await page
        .getByText("You’re the only member here", { exact: true })
        .count()) > 0
    ) {
      await expect(
        page.getByRole("button", { name: "Send ask" }),
      ).toBeDisabled();
      unproven.push(
        "The live #general channel currently has no other ask recipient, so the multi-member draft state was not available.",
      );
      await capture(page, "03-asks-no-other-recipient");
    } else {
      const recipientValues = await askRecipient
        .locator("option")
        .evaluateAll((options) =>
          options
            .map((option) => (option as HTMLOptionElement).value)
            .filter(Boolean),
        );
      const eligibleRecipients = recipientValues.filter(
        (pubkey) => pubkey.toLowerCase() !== identity.pubkey.toLowerCase(),
      );
      expect(eligibleRecipients.length).toBeGreaterThan(0);
      await askRecipient.selectOption(eligibleRecipients[0]);
      await expect(askRecipient).not.toHaveValue(identity.pubkey);
      await page
        .getByLabel("What needs a response?")
        .fill("Canary ask draft, not sent");
      await page
        .getByLabel("Context")
        .fill("Reviewing the recipient and draft state only.");
      await capture(page, "03-asks-recipient-draft-not-sent");
    }

    needsApi.push(
      "Ask decision reasons need a real eligible human recipient. The canary fixture cannot verify one, and the relay rejects Approval asks addressed to agents.",
    );

    await page.goto(`/#/team/detail/${identity.pubkey}`);
    await expect(page.getByTestId("company-team-member-profile")).toBeVisible();
    await capture(page, "05-team-human-owner-profile");

    await inspectManagedAgent(page, needsApi);

    const authState = await page.evaluate((successKey) => {
      const testWindow = window as Window & Record<string, unknown>;
      return Number(testWindow[successKey] ?? 0);
    }, AUTH_SUCCESS_KEY);
    expect(authEventIds.size).toBeGreaterThan(0);
    expect(acceptedAuthCount).toBeGreaterThan(0);
    expect(authState).toBeGreaterThan(0);
    console.log("CANARY_NEEDS_API", JSON.stringify(needsApi));
    console.log("CANARY_UNPROVEN", JSON.stringify(unproven));
    expect(canaryFindings, canaryFindings.join("\n")).toEqual([]);
  });

  test("walks ask destination, type, and zoom states without submitting", async ({
    page,
  }) => {
    test.setTimeout(240_000);
    page.setDefaultTimeout(12_000);
    await installCanaryPage(page);

    await page.goto("/#/asks/new");
    await expect(
      page.getByRole("heading", { name: "Raise an ask" }),
    ).toBeVisible();
    const channel = page.getByLabel("Channel", { exact: true });
    await expect(channel).toBeVisible();
    await expect
      .poll(async () => channel.locator("option").count(), { timeout: 15_000 })
      .toBeGreaterThan(1);
    const chooseThread = page.getByRole("button", {
      name: "Choose a thread",
    });
    await expect(chooseThread).toBeDisabled();
    await expect(
      page.getByRole("button", { name: "Cancel", exact: true }),
    ).toBeVisible();
    await capture(page, "03-asks-channel-step");
    await channel.selectOption(account.channel);

    await expect(chooseThread).toBeEnabled();
    await channel.focus();
    await page.keyboard.press("Tab");
    await expect(chooseThread).toBeFocused();
    await page.keyboard.press("Enter");
    const threadSelect = page.getByLabel("Thread", { exact: true });
    const emptyThreadsHeading = page.getByRole("heading", {
      name: "No threads in this channel yet",
    });
    await expect
      .poll(
        async () => {
          if (await emptyThreadsHeading.isVisible()) return "empty";
          return (await threadSelect.isEnabled()) ? "ready" : "loading";
        },
        { timeout: 15_000 },
      )
      .not.toBe("loading");
    const hasEmptyThreadState = await emptyThreadsHeading.isVisible();
    const startNewThread = hasEmptyThreadState
      ? page.getByRole("button", { name: "Start a thread", exact: true })
      : page.getByRole("button", {
          name: "Start a new thread",
          exact: true,
        });
    if (!hasEmptyThreadState) {
      await expect(
        page.getByRole("button", { name: "Cancel", exact: true }),
      ).toHaveCount(0);
    }
    await capture(
      page,
      hasEmptyThreadState ? "03-asks-empty-threads" : "03-asks-threads-step",
    );
    await startNewThread.focus();
    await page.keyboard.press("Space");
    await expect(page.getByLabel("New thread title")).toBeVisible();
    const cancelNewThread = page.getByRole("button", {
      name: "Cancel",
      exact: true,
    });
    await expect(cancelNewThread).toBeVisible();
    await page
      .getByLabel("New thread title")
      .fill("Canary draft discussion, not sent");
    const openingContext = page.getByLabel("Opening context, optional");
    await openingContext.fill(
      "Checking the thread destination and keyboard flow only.",
    );
    await capture(page, "03-asks-new-thread-destination-not-sent");
    await page.setViewportSize({ width: 1728, height: 1117 });
    const askStep = await page
      .locator(".colony-ask-context-step")
      .boundingBox();
    expect(askStep?.width).toBe(1140);
    await page.setViewportSize({ width: 1440, height: 900 });
    await openingContext.press("Tab");
    const continueButton = page.getByRole("button", {
      name: "Continue to ask",
    });
    await expect(continueButton).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(cancelNewThread).toBeFocused();
    await page.keyboard.press("Shift+Tab");
    await expect(continueButton).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(
      page.getByRole("region", { name: "Ask details" }),
    ).toBeVisible();
    await expect(page.getByLabel("What needs a response?")).toBeVisible();

    const rootBefore = await page.evaluate(() =>
      Number.parseFloat(getComputedStyle(document.documentElement).fontSize),
    );
    const modifier = await page.evaluate(() =>
      /mac|iphone|ipad|ipod/i.test(navigator.platform) ? "Meta" : "Control",
    );
    await page.keyboard.press(`${modifier}+Equal`);
    await expect
      .poll(() =>
        page.evaluate(() =>
          Number.parseFloat(
            getComputedStyle(document.documentElement).fontSize,
          ),
        ),
      )
      .toBeGreaterThan(rootBefore);
    await capture(page, "03-asks-text-zoom-in");
    await page.keyboard.press(`${modifier}+Minus`);
    await expect
      .poll(() =>
        page.evaluate(() =>
          Number.parseFloat(
            getComputedStyle(document.documentElement).fontSize,
          ),
        ),
      )
      .toBeCloseTo(rootBefore, 0);

    for (const label of [
      "Approval",
      "Question",
      "Choice",
      "Checklist",
      "Verdict",
      "Hire proposal",
    ]) {
      const askType = page.getByRole("button", { name: label, exact: true });
      await askType.click();
      if (label === "Hire proposal") {
        await expect(
          page.getByRole("heading", { name: "Propose a hire" }),
        ).toBeVisible();
        await capture(page, "03-asks-type-hire-proposal-not-sent");
        continue;
      }
      await expect(askType).toHaveAttribute("aria-pressed", "true");
      if (label === "Choice") {
        await expect(page.getByLabel("Choices, one per line")).toBeVisible();
      }
      if (label === "Checklist") {
        await expect(
          page.getByLabel("Items to confirm, one per line"),
        ).toBeVisible();
      }
      await capture(
        page,
        `03-asks-type-${label.toLowerCase().replaceAll(" ", "-")}-not-sent`,
      );
    }
  });

  test("inspects company, AI spend, hiring, and settings surfaces", async ({
    page,
  }) => {
    test.setTimeout(900_000);
    page.setDefaultTimeout(15_000);
    page.setDefaultNavigationTimeout(15_000);
    const findings: string[] = [];
    const unproven: string[] = [];
    const needsApi: string[] = [];
    await installCanaryPage(page);

    const inspectRoute = async (
      label: string,
      route: string,
      marker: string,
      screenshotName: string,
    ) => {
      await captureReadOnlyRoute(
        page,
        findings,
        label,
        async () => {
          await page.goto(route);
          await expect(page.getByTestId(marker)).toBeVisible();
        },
        screenshotName,
      );
    };

    await inspectRoute(
      "Team list",
      "/#/team",
      "company-team-screen",
      "05-team-list-read-only",
    );

    needsApi.push(
      "Founder handoff requires a real canary hire proposal and authorized founder-review record; none was available for this run, and no proposal was submitted to create one.",
    );

    for (const section of [
      "privacy",
      "appearance",
      "profile",
      "security",
    ] as const) {
      await page.goto("/#/today/needs-you");
      await openSettings(page, section);
      const marker =
        section === "privacy"
          ? "settings-privacy"
          : section === "appearance"
            ? "settings-appearance"
            : section === "profile"
              ? "settings-profile"
              : "settings-account-security";
      await expect(page.getByTestId(marker)).toBeVisible();
      if (section === "privacy") {
        await expect(
          page.getByRole("checkbox", {
            name: "Show message text in desktop notifications",
          }),
        ).toBeVisible();
        await expect(
          page.getByRole("checkbox", {
            name: "Share typing activity with the conversation",
          }),
        ).toBeVisible();
      }
      await capture(page, `16-settings-${section}-read-only`);
    }

    unproven.push(
      "Fresh-account onboarding is unreachable with the already-onboarded canary owner fixture; the live onboarding flow was not reset or replaced.",
      "Batch 2 Flutter screens were not exercised in the signed-in desktop canary browser; no Flutter canary runtime was available in this suite.",
    );
    console.log(`CANARY_SURFACE_FINDINGS ${JSON.stringify(findings)}`);
    console.log(`CANARY_SURFACE_NEEDS_API ${JSON.stringify(needsApi)}`);
    console.log(`CANARY_SURFACE_UNPROVEN ${JSON.stringify(unproven)}`);
    expect(findings, findings.join("\n")).toEqual([]);
  });

  test("captures read-only canary routes after any write quota limit", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    page.setDefaultTimeout(10_000);
    page.setDefaultNavigationTimeout(10_000);
    const findings: string[] = [];
    await installCanaryPage(page);

    await captureReadOnlyRoute(
      page,
      findings,
      "Needs you",
      async () => {
        await page.goto("/#/today/needs-you");
        await expect(page.getByTestId("app-sidebar")).toBeVisible();
        await expect(
          page.getByTestId("cofounder-needs-you-screen"),
        ).toBeVisible();
        await expect(page.getByTestId("channel-general")).toBeVisible();
        const state = await waitForNeedsMeSettled(page);
        if (state === "loading") {
          throw new Error(`Needs you ended in ${state}.`);
        }
      },
      "01-needs-you-read-only",
    );

    await captureReadOnlyRoute(
      page,
      findings,
      "Source thread",
      async () => {
        await page.goto(
          `/#/channels/${account.channel}?messageId=${account.rootId}&threadRootId=${account.rootId}`,
        );
        const sourceRow = page
          .getByTestId("message-timeline")
          .locator(`[data-message-id="${account.rootId}"]`)
          .first();
        await expect(sourceRow).toBeVisible({ timeout: 30_000 });
        await expect(
          page.getByRole("textbox", { name: "Message #general…" }),
        ).toBeVisible();
        await expect(
          page.getByRole("textbox", { name: "Reply in thread…" }),
        ).toBeVisible();
        await expect
          .poll(() => page.locator(".colony-ask-card").count(), {
            timeout: 15_000,
          })
          .toBeGreaterThan(0);
        await assertAskCardsSettle(page);
      },
      "03-thread-source-read-only",
    );

    await captureReadOnlyRoute(
      page,
      findings,
      "Team human owner profile",
      async () => {
        await page.goto(`/#/team/detail/${identity.pubkey}`);
        await expect(
          page.getByTestId("company-team-member-profile"),
        ).toBeVisible();
      },
      "05-team-human-owner-profile-read-only",
    );

    console.log(`CANARY_READ_ONLY_FINDINGS ${JSON.stringify(findings)}`);
    expect(findings, findings.join("\n")).toEqual([]);
  });
});
