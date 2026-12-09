import { expect, test } from "@playwright/test";
import { hexToBytes } from "@noble/hashes/utils.js";
import { finalizeEvent } from "nostr-tools/pure";

import {
  KIND_ASK_ACTION,
  KIND_STREAM_MESSAGE,
} from "../../src/shared/constants/kinds";
import { installBridge, TEST_IDENTITIES } from "../helpers/bridge";
import { assertRelaySeeded } from "../helpers/seed";

const LIVE_ENABLED = process.env.BUZZ_E2E_COMPANY_ASKS_LIVE === "1";
const RELAY_HTTP = process.env.BUZZ_E2E_RELAY_URL ?? "http://localhost:3000";
const RELAY_WS = RELAY_HTTP.replace(/^http/, "ws");
const SECOND_RELAY_WS = process.env.BUZZ_E2E_COMPANY_ASKS_SECOND_RELAY_URL;
const RELAY_SELF_PUBKEY = process.env.BUZZ_E2E_COMPANY_ASKS_RELAY_SELF_PUBKEY;
const GENERAL_CHANNEL_ID = "9f28288a-d724-587a-9709-92dc7f967110";

async function publishEvent(
  relayHttpUrl: string,
  privateKeyHex: string,
  template: {
    kind: number;
    created_at: number;
    content: string;
    tags: string[][];
  },
) {
  const event = finalizeEvent(template, hexToBytes(privateKeyHex));
  const response = await fetch(`${relayHttpUrl}/events`, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      "X-Pubkey": event.pubkey,
    },
    body: JSON.stringify(event),
  });
  if (!response.ok) {
    throw new Error(
      `Relay rejected kind ${event.kind} with HTTP ${response.status}: ${await response.text()}`,
    );
  }
  return event;
}

test.describe("company asks live relay journey", () => {
  test.skip(
    !LIVE_ENABLED,
    "set BUZZ_E2E_COMPANY_ASKS_LIVE=1 for the isolated live relay gate",
  );

  test.beforeAll(async () => {
    test.setTimeout(90_000);
    await assertRelaySeeded();
  });
});
