import { expect, test } from "@playwright/test";

import { installRelayBridge, TEST_IDENTITIES } from "../helpers/bridge";

const LIVE_ENABLED = process.env.BUZZ_E2E_COMPANY_TEAM_LIVE === "1";
const COMMUNITY_A_ID = "company-team-live-a";
const COMMUNITY_B_ID = "company-team-live-b";

function required(name: string, value: string | undefined): string {
  if (!value) throw new Error(`${name} is required for the live Team gate`);
  return value;
}

function websocketUrl(httpUrl: string): string {
  return httpUrl.replace(/^http/, "ws");
}

async function relaySelfPubkey(relayHttpUrl: string): Promise<string> {
  const response = await fetch(new URL("/", relayHttpUrl), {
    headers: { Accept: "application/nostr+json" },
  });
  if (!response.ok) throw new Error("The live relay NIP-11 request failed.");
  const relayInfo: unknown = await response.json();
  if (
    relayInfo === null ||
    typeof relayInfo !== "object" ||
    typeof (relayInfo as { self?: unknown }).self !== "string"
  ) {
    throw new Error("The live relay does not advertise its signing identity.");
  }
  return (relayInfo as { self: string }).self;
}

test.describe("company Team live relay journey", () => {
  test.skip(
    !LIVE_ENABLED,
    "set BUZZ_E2E_COMPANY_TEAM_LIVE=1 for the isolated live relay gate",
  );
});
