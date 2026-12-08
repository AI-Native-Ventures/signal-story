import { expect, test } from "@playwright/test";
import type { Page } from "@playwright/test";

import { waitForAnimations } from "../helpers/animations";
import { openChannel } from "../helpers/shell";
import { prepareMapShell } from "./mapShellTestSupport";

/**
 * Things the sidebar shell does that the map shell must do too: the relay
 * unreachable card, Cmd/Ctrl+F search scoped to the channel, and the cloud
 * mark on a chat with an agent that runs elsewhere.
 */

const CONNECT_ERROR = "relay unreachable: could not connect to relay";
const RELAY_AUTH_ERROR = "Relay authentication rejected.";
const OWNER = "deadbeef".repeat(8);
const REMOTE = "ed".repeat(32);
const PERSON = "ab".repeat(32);
const CLOUD_LABEL = "Not managed on this device";

type RelayConnectionState = "connected" | "disconnected";

async function openMap(
  page: Page,
  options: { width?: number; height?: number; theme?: "light" | "dark" } = {},
  customizeMock?: Parameters<typeof prepareMapShell>[1]["customizeMock"],
) {
  await prepareMapShell(page, {
    theme: options.theme ?? "light",
    width: options.width ?? 1440,
    height: options.height ?? 900,
    featureEnabled: true,
    customizeMock,
  });
  await page.goto("/#/");
  await expect(page.getByTestId("map-shell-bar")).toBeVisible();
}

async function setRelayConnectionState(
  page: Page,
  state: RelayConnectionState,
) {
  await page.waitForFunction(
    (wanted) =>
      typeof (
        window as Window & {
          __BUZZ_E2E_SET_RELAY_CONNECTION_STATE__?: unknown;
        }
      ).__BUZZ_E2E_SET_RELAY_CONNECTION_STATE__ === "function" &&
      (wanted !== "disconnected" ||
        (
          window as Window & {
            __BUZZ_E2E_GET_RELAY_CONNECTION_STATE__?: () => string;
          }
        ).__BUZZ_E2E_GET_RELAY_CONNECTION_STATE__?.() === "connected"),
    state,
  );
  await page.evaluate((next) => {
    (
      window as Window & {
        __BUZZ_E2E_SET_RELAY_CONNECTION_STATE__?: (s: string) => void;
      }
    ).__BUZZ_E2E_SET_RELAY_CONNECTION_STATE__?.(next);
  }, state);
}

async function setChannelsReadError(page: Page, error: string | null) {
  await page.evaluate((next) => {
    const mock = (
      window as Window & {
        __BUZZ_E2E__?: { mock?: { channelsReadError?: string } };
      }
    ).__BUZZ_E2E__?.mock;
    if (!mock) throw new Error("Mock bridge config is not installed.");
    if (next === null) delete mock.channelsReadError;
    else mock.channelsReadError = next;
  }, error);
}

test.describe("relay unreachable card in the map shell", () => {
  test("shows under the top bar without covering it or moving the map, and recovers", async ({
    page,
  }) => {
    await openMap(page, { width: 1728, height: 1117 }, (base) => ({
      ...base,
      channelsReadError: CONNECT_ERROR,
    }));
    const bar = page.getByTestId("map-shell-bar");
    const map = page.getByTestId("cofounder-company-map");
    await expect(map).toBeVisible();
    const barBefore = await bar.boundingBox();
    const mapBefore = await map.boundingBox();

    await setRelayConnectionState(page, "disconnected");
    const card = page.getByTestId("sidebar-relay-unreachable");
    await expect(card).toBeVisible();
    await expect(card).toContainText("Can't reach the relay");
    await expect(card).toContainText("Click to connect");

    // Under the bar, not over it; the bar and the map do not move.
    // (The card slides in; once settled it sits under the bar.)
    await expect
      .poll(async () => (await card.boundingBox())!.y)
      .toBeGreaterThanOrEqual(barBefore!.y + barBefore!.height);
    expect(await bar.boundingBox()).toEqual(barBefore);
    expect(await map.boundingBox()).toEqual(mapBefore);
    await waitForAnimations(page);

    // The same recovery as the sidebar: reconnect, "Connected", then it goes.
    await setChannelsReadError(page, null);
    await page.getByTestId("sidebar-reconnect").click();
    await setRelayConnectionState(page, "connected");
    await expect(card).toContainText("Connected");
    await expect(card).toBeHidden({ timeout: 10_000 });
  });

  test("the card can be dismissed and its buttons reached by keyboard", async ({
    page,
  }) => {
    await openMap(page, {}, (base) => ({
      ...base,
      channelsReadError: CONNECT_ERROR,
    }));
    await setRelayConnectionState(page, "disconnected");
    const card = page.getByTestId("sidebar-relay-unreachable");
    await expect(card).toBeVisible();
    const reconnect = page.getByTestId("sidebar-reconnect");
    await reconnect.focus();
    await expect(reconnect).toBeFocused();
    await page.keyboard.press("Enter");
    await card
      .getByRole("button", { name: "Dismiss relay notification" })
      .click({ force: true });
    await expect(card).toBeHidden();
  });

  test("an application error (auth rejected) shows the plain notice with a retry", async ({
    page,
  }) => {
    await openMap(page, {}, (base) => ({
      ...base,
      channelsReadError: RELAY_AUTH_ERROR,
    }));
    await setRelayConnectionState(page, "disconnected");
    const notice = page.getByTestId("relay-error-overlay");
    await expect(notice).toBeVisible();
    await expect(notice).toContainText(
      "Colony could not reach this community. Try again.",
    );
    await expect(page.getByTestId("sidebar-relay-unreachable")).toHaveCount(0);
    await expect(page.getByTestId("relay-error-overlay-retry")).toBeVisible();
  });

  test("on a phone the card fits the width, under the bar", async ({
    page,
  }) => {
    await openMap(page, { width: 390, height: 844 }, (base) => ({
      ...base,
      channelsReadError: CONNECT_ERROR,
    }));
    await setRelayConnectionState(page, "disconnected");
    const card = page.getByTestId("sidebar-relay-unreachable");
    await expect(card).toBeVisible();
    const bar = await page.getByTestId("map-shell-bar").boundingBox();
    await expect
      .poll(async () => (await card.boundingBox())!.y)
      .toBeGreaterThanOrEqual(bar!.y + bar!.height);
    const box = await card.boundingBox();
    expect(box!.x).toBeGreaterThanOrEqual(0);
    expect(box!.x + box!.width).toBeLessThanOrEqual(390);
  });
});

test.describe("search scoped to the channel in the map shell", () => {
  test("Cmd/Ctrl+F in a channel opens search with the channel's scope chip", async ({
    page,
  }) => {
    await openMap(page);
    await openChannel(page, "general");
    await expect(page.getByTestId("chat-title")).toHaveText("general");
    await page.keyboard.press("ControlOrMeta+f");
    await expect(page.getByTestId("search-channel-scope-chip")).toHaveText(
      /#general/,
    );
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("search-channel-scope-chip")).toHaveCount(0);
  });

  test("on the map home Cmd/Ctrl+F opens no channel-scoped search", async ({
    page,
  }) => {
    await openMap(page);
    await page.keyboard.press("ControlOrMeta+f");
    await expect(page.getByTestId("search-channel-scope-chip")).toHaveCount(0);
  });
});

test.describe("cloud mark on a chat with an agent that runs elsewhere", () => {
  async function openChatsWithRemoteAgent(
    page: Page,
    options: { theme?: "light" | "dark"; width?: number; height?: number } = {},
  ) {
    await openMap(page, options, (base) => ({
      ...base,
      managedAgents: [],
      searchProfiles: [
        ...(base.searchProfiles ?? []),
        {
          pubkey: REMOTE,
          displayName: "Remote Scout",
          ownerPubkey: OWNER,
          isAgent: true,
        },
        { pubkey: PERSON, displayName: "Pat Person", isAgent: false },
      ],
      relayAgents: [
        ...(base.relayAgents ?? []),
        {
          pubkey: REMOTE,
          name: "Remote Scout",
          ownerPubkey: OWNER,
          respondTo: "owner-only",
          channelNames: ["general"],
          status: "offline",
        },
      ],
    }));
    await expect
      .poll(
        () =>
          page.evaluate(() => {
            const client = window.__BUZZ_E2E_QUERY_CLIENT__;
            return ["identity", "managed-agents", "relay-agents"].map(
              (key) => client?.getQueryState([key])?.status,
            );
          }),
        { timeout: 10_000 },
      )
      .toEqual(["success", "success", "success"]);
    const ids = await page.evaluate(
      async ({ remote, person }) => {
        const invoke = window.__BUZZ_E2E_INVOKE_MOCK_COMMAND__;
        const agentDm = (await invoke?.("open_dm", {
          pubkeys: [remote],
        })) as { id: string };
        const personDm = (await invoke?.("open_dm", {
          pubkeys: [person],
        })) as { id: string };
        await window.__BUZZ_E2E_QUERY_CLIENT__?.invalidateQueries();
        return { agent: agentDm.id, person: personDm.id };
      },
      { remote: REMOTE, person: PERSON },
    );
    await page.getByTestId("map-shell-chats-button").click();
    await expect(page.getByTestId("map-shell-chats-popover")).toBeVisible();
    await waitForAnimations(page);
    return ids;
  }

  test("the row carries the sidebar's cloud and its name says why, without moving the controls", async ({
    page,
  }) => {
    const ids = await openChatsWithRemoteAgent(page, {
      width: 1728,
      height: 1117,
    });
    const agentRow = page.getByTestId(`map-shell-dm-${ids.agent}`);
    await expect(agentRow).toBeVisible();
    const mark = page.getByTestId(`map-shell-dm-${ids.agent}-provenance`);
    await expect(mark).toHaveAttribute("title", CLOUD_LABEL);
    await expect(mark.locator("svg.lucide-cloud")).toBeVisible();
    await expect(agentRow).toHaveAccessibleName(new RegExp(CLOUD_LABEL));
    // A chat with a person has none.
    await expect(
      page.getByTestId(`map-shell-dm-${ids.person}-provenance`),
    ).toHaveCount(0);

    // The controls keep their places: the more control sits at the standard
    // 6px from the item's right edge (the mark takes room from the name, not
    // from the controls), and the mark ends before it.
    await agentRow.hover();
    const item = await agentRow.locator("xpath=..").boundingBox();
    const more = await page
      .getByTestId(`map-shell-row-more-${ids.agent}`)
      .boundingBox();
    const markBox = await mark.boundingBox();
    expect(item!.x + item!.width - (more!.x + more!.width)).toBe(6);
    expect(markBox!.x + markBox!.width).toBeLessThanOrEqual(more!.x);
    await waitForAnimations(page);
  });
});
