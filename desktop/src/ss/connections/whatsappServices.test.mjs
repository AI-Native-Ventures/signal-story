// P1-T17 fix round 1 (R153): the WhatsApp binding over Colony's endpoints. Colony and the Signal Story link route are
// plain fakes: no network, no key. Every test names the wiring it proves and fails when that wiring is removed.
import assert from "node:assert/strict";
import { test } from "node:test";
import { createWhatsAppApi, webhookUrlFor } from "./whatsappServices.ts";

const ORIGIN = "https://api.canary.signalstory.co.za";
const ID = "5195e000-0000-4000-8000-0000000000aa";
const DRAFT = {
  number: "+27 60 000 0000",
  name: "Signal Story",
  method: "sms",
};

function available(overrides = {}) {
  return [
    {
      wabaId: "waba-1",
      numbers: [
        {
          phoneNumberId: "pn-1",
          displayPhoneNumber: "+27 60 000 0000",
          verifiedName: "Signal Story",
          quality: "green",
          status: "CONNECTED",
          ready: true,
          connectionId: null,
          ...overrides,
        },
      ],
    },
  ];
}

function harness({
  accounts = available(),
  addResult,
  linkError,
  relay = "wss://relay.test",
} = {}) {
  const calls = { available: 0, add: [], link: [] };
  const colony = {
    status: async () => {
      throw new Error("not used");
    },
    available: async () => {
      calls.available++;
      return accounts;
    },
    add: async (url, input) => {
      calls.add.push({ url, input });
      return (
        addResult ?? [
          {
            phoneNumberId: "pn-1",
            ok: true,
            connectionId: ID,
            code: null,
            message: null,
            templatesCopied: null,
            templatesFailed: null,
          },
        ]
      );
    },
  };
  const api = createWhatsAppApi({
    relayUrl: () => relay,
    publicOrigin: ORIGIN,
    linkConnection: async (connectionId) => {
      if (linkError) throw linkError;
      calls.link.push(connectionId);
    },
    colony,
  });
  return { api, calls };
}

test("the webhook address is the public origin, /hooks/whatsapp/ and the connection id", () => {
  assert.equal(webhookUrlFor(ORIGIN, ID), `${ORIGIN}/hooks/whatsapp/${ID}`);
  assert.equal(
    webhookUrlFor(`${ORIGIN}/`, ID),
    `${ORIGIN}/hooks/whatsapp/${ID}`,
  );
});

test("Send the code: a number Meta lists is added to Colony, linked here, and the webhook address comes back", async () => {
  const { api, calls } = harness();
  const added = await api.requestWhatsappCode(DRAFT);
  assert.deepEqual(added, {
    connectionId: ID,
    webhookUrl: `${ORIGIN}/hooks/whatsapp/${ID}`,
  });
  assert.deepEqual(calls.add, [
    {
      url: "wss://relay.test",
      input: { wabaId: "waba-1", phoneNumberIds: ["pn-1"] },
    },
  ]);
  assert.deepEqual(
    calls.link,
    [ID],
    "the id goes to Signal Story's link route, and nothing else does",
  );
});

test("a number Colony already has is linked without adding it again", async () => {
  const { api, calls } = harness({ accounts: available({ connectionId: ID }) });
  const added = await api.requestWhatsappCode(DRAFT);
  assert.equal(added.connectionId, ID);
  assert.equal(calls.add.length, 0);
  assert.deepEqual(calls.link, [ID]);
});

test("the typed number matches however it is spaced", async () => {
  const { api } = harness();
  for (const number of [
    "27600000000",
    "+27-60-000-0000",
    "+27 (60) 000 0000",
  ]) {
    assert.equal(
      (await api.requestWhatsappCode({ ...DRAFT, number })).connectionId,
      ID,
      number,
    );
  }
});

test("a number that is not in Meta's list is refused in words and nothing is added or linked", async () => {
  const { api, calls } = harness();
  await assert.rejects(
    () => api.requestWhatsappCode({ ...DRAFT, number: "+27 61 111 1111" }),
    {
      message:
        "That number is not in your WhatsApp account. Add it in Meta first, then try again.",
    },
  );
  assert.equal(calls.add.length, 0);
  assert.equal(calls.link.length, 0);
});

test("a number Meta has not finished setting up is refused before Colony is asked", async () => {
  const { api, calls } = harness({ accounts: available({ ready: false }) });
  await assert.rejects(() => api.requestWhatsappCode(DRAFT), {
    message:
      "Meta has not finished setting that number up. Try again in a few minutes.",
  });
  assert.equal(calls.add.length, 0);
  assert.equal(calls.link.length, 0);
});

test("Colony's refusal to add keeps its own words, and the number is not linked", async () => {
  const { api, calls } = harness({
    addResult: [
      {
        phoneNumberId: "pn-1",
        ok: false,
        connectionId: null,
        code: "token",
        message: "Meta turned the key away.",
        templatesCopied: null,
        templatesFailed: null,
      },
    ],
  });
  await assert.rejects(() => api.requestWhatsappCode(DRAFT), {
    message: "Meta turned the key away.",
  });
  assert.equal(calls.link.length, 0);
  const none = harness({ addResult: [] });
  await assert.rejects(() => none.api.requestWhatsappCode(DRAFT), {
    message: "The number could not be added. Try again.",
  });
});

test("the relay's refusal to link is shown in its words, or ours when it sent none", async () => {
  const refused = harness({
    linkError: new Error("Colony does not know that number."),
  });
  await assert.rejects(() => refused.api.requestWhatsappCode(DRAFT), {
    message: "Colony does not know that number.",
  });
  const silent = harness({ linkError: new Error("") });
  await assert.rejects(() => silent.api.requestWhatsappCode(DRAFT), {
    message: "The number was added but could not be linked here. Try again.",
  });
});

test("with no company open nothing is asked of Colony", async () => {
  const { api, calls } = harness({ relay: null });
  await assert.rejects(() => api.requestWhatsappCode(DRAFT), {
    message:
      "No company is open, so the number cannot be added. Open your company and try again.",
  });
  assert.equal(calls.available, 0);
});

test("the overview is Colony's numbers, caps and quality", async () => {
  const api = createWhatsAppApi({
    relayUrl: () => "https://relay.test",
    publicOrigin: ORIGIN,
    linkConnection: async () => {},
    colony: {
      status: async () => ({
        dailyNewChatCap: 250,
        numbers: [
          {
            connectionId: "c1",
            verifiedName: "Signal Story",
            displayPhoneNumber: "+27 60 000 0000",
            quality: "green",
            dailyNewChatCap: 30,
            newChatsSentToday: 4,
          },
          {
            connectionId: "c2",
            verifiedName: null,
            displayPhoneNumber: "+27 61 111 1111",
            quality: null,
            dailyNewChatCap: null,
            newChatsSentToday: 0,
          },
        ],
      }),
      available: async () => [],
      add: async () => [],
    },
  });
  assert.deepEqual(await api.whatsappOverview(), {
    numbers: [
      {
        id: "c1",
        verifiedName: "Signal Story",
        quality: "GREEN",
        dailyNewChatCap: 30,
        sentToday: 4,
      },
      {
        id: "c2",
        verifiedName: "+27 61 111 1111",
        quality: "UNKNOWN",
        dailyNewChatCap: 250,
        sentToday: 0,
      },
    ],
    newChatsPerDay: "250",
  });
});
