import assert from "node:assert/strict";
import test from "node:test";

import { buildChatsTeamRows, splitChatsTeamRows } from "./chatsMenuTeam.ts";

const key = (letter) => letter.repeat(64);
const ME = key("a");
const SCOUT = key("b");
const SALES = key("c");
const OPERATIONS = key("d");
const FINANCE = key("e");
const BRAND = key("f");
const ZAINA = key("1");

function employee(pubkey, name, extra = {}) {
  return {
    pubkey,
    kind: "employee",
    fallbackName: name,
    role: null,
    managedAgent: { name },
    relayAgent: null,
    position: null,
    ...extra,
  };
}

function person(pubkey, extra = {}) {
  return {
    pubkey,
    kind: "human",
    fallbackName: null,
    role: "admin",
    managedAgent: null,
    relayAgent: null,
    position: null,
    ...extra,
  };
}

/** A direct chat, with the one other person in it (none for a group or a note to self). */
const chat = (id, ...participants) => {
  const others = participants.filter((pubkey) => pubkey !== ME);
  return { id, partnerPubkey: others.length === 1 ? others[0] : null };
};

const slots = [
  { functionId: "sales", state: "filled", leadPubkey: SALES },
  { functionId: "operations", state: "filled", leadPubkey: OPERATIONS },
  { functionId: "customer_success", state: "empty", leadPubkey: null },
  { functionId: "finance", state: "filled", leadPubkey: FINANCE },
  { functionId: "brand", state: "filled", leadPubkey: BRAND },
];

const members = [
  person(ME, { role: "owner" }),
  employee(BRAND, "Head of Brand"),
  employee(FINANCE, "Head of Finance"),
  employee(SCOUT, "Scout"),
  employee(OPERATIONS, "Head of Operations"),
  employee(SALES, "Head of Sales"),
  person(ZAINA),
];
const names = { [ZAINA]: "Zaina Ramadhani", [ME]: "Basheer Phiri" };

const summary = (rows) =>
  rows.map((row) =>
    row.kind === "chat"
      ? `chat:${row.label}:${row.channelId}`
      : `member:${row.label}`,
  );

test("the team is listed whether or not a chat with each teammate exists yet", () => {
  // GUARD: `buildChatsTeamRows` reads the team, not the chats. The menu used to list existing
  // chats only, so a Head of Sales, Finance or Operations nobody had written to was missing.
  const rows = buildChatsTeamRows({
    chats: [
      chat("dm-brand", ME, BRAND),
      chat("dm-scout", SCOUT, ME),
      chat("dm-self", ME),
      chat("dm-zaina", ME, ZAINA),
    ],
    chatLabels: {
      "dm-brand": "Head of Brand",
      "dm-scout": "Scout",
      "dm-self": "You",
      "dm-zaina": "zainaramz23, Zaina Ramadhani",
    },
    members,
    slots,
    names,
    currentPubkey: ME,
  });

  assert.deepEqual(summary(rows), [
    // Scout, then the lead of each part of the company in map order, then the people.
    "chat:Scout:dm-scout",
    "member:Head of Sales",
    "member:Head of Operations",
    "member:Head of Finance",
    "chat:Head of Brand:dm-brand",
    // A person is named by their profile name, not by the chat's composed label.
    "chat:Zaina Ramadhani:dm-zaina",
    // Chats outside the team stay, after it.
    "chat:You:dm-self",
  ]);
  const sales = rows.find((row) => row.label === "Head of Sales");
  assert.deepEqual(sales, {
    kind: "member",
    pubkey: SALES,
    label: "Head of Sales",
    isAgent: true,
  });
  const zaina = rows.find((row) => row.label === "Zaina Ramadhani");
  assert.deepEqual(zaina.member, { pubkey: ZAINA, isAgent: false });
});

test("an older copy of an employee does not add a second row with the same name", () => {
  const OLD_SCOUT = key("7");
  const OLD_SALES = key("8");
  const rows = buildChatsTeamRows({
    chats: [chat("dm-scout", ME, SCOUT)],
    chatLabels: { "dm-scout": "Scout" },
    members: [
      ...members,
      // The relay still remembers these from an older install: no chat, not run by this app,
      // not on the company map.
      employee(OLD_SCOUT, "Scout", { managedAgent: null }),
      // This app still holds an older Head of Sales beside the one the map names.
      employee(OLD_SALES, "Head of Sales"),
    ],
    slots,
    names,
    currentPubkey: ME,
  });
  const labels = rows.map((row) => row.label);
  assert.equal(labels.filter((label) => label === "Scout").length, 1);
  assert.equal(labels.filter((label) => label === "Head of Sales").length, 1);
  assert.equal(
    rows.find((row) => row.label === "Head of Sales").pubkey,
    SALES,
    "the lead the map names wins",
  );
});

test("paused and terminated teammates, and people outside the company, are left out", () => {
  const PAUSED = key("2");
  const GONE = key("3");
  const GUEST = key("4");
  const rows = buildChatsTeamRows({
    chats: [],
    chatLabels: {},
    members: [
      employee(SCOUT, "Scout"),
      employee(PAUSED, "Bookkeeper", {
        position: { head: { status: "paused" } },
      }),
      employee(GONE, "Writer", {
        position: { head: { status: "terminated" } },
      }),
      person(GUEST, { role: null }),
      person(ZAINA),
    ],
    slots: [],
    names: { [GUEST]: "A guest", [ZAINA]: "Zaina Ramadhani" },
    currentPubkey: ME,
  });
  assert.deepEqual(summary(rows), ["member:Scout", "member:Zaina Ramadhani"]);
});

test("before the team has loaded the menu shows the chats it always showed", () => {
  const rows = buildChatsTeamRows({
    chats: [chat("dm-scout", ME, SCOUT), chat("dm-group", ME, SCOUT, ZAINA)],
    chatLabels: { "dm-scout": "Scout", "dm-group": "Scout, Zaina" },
    members: [],
    slots: [],
    names: {},
    currentPubkey: ME,
  });
  assert.deepEqual(summary(rows), [
    "chat:Scout:dm-scout",
    "chat:Scout, Zaina:dm-group",
  ]);
  assert.equal(rows[0].member, null);
});

test("a group chat is never taken for the chat with one teammate", () => {
  const rows = buildChatsTeamRows({
    chats: [chat("dm-group", ME, SCOUT, ZAINA)],
    chatLabels: { "dm-group": "Scout, Zaina" },
    members: [employee(SCOUT, "Scout"), person(ZAINA)],
    slots: [],
    names: { [ZAINA]: "Zaina Ramadhani" },
    currentPubkey: ME,
  });
  assert.deepEqual(summary(rows), [
    "member:Scout",
    "member:Zaina Ramadhani",
    "chat:Scout, Zaina:dm-group",
  ]);
});

test("an employee that runs on another machine is on the team; one that is gone is not", () => {
  const ELSEWHERE = key("5");
  const GONE = key("6");
  const rows = buildChatsTeamRows({
    chats: [],
    chatLabels: {},
    members: [
      employee(ELSEWHERE, "Designer", {
        managedAgent: null,
        relayAgent: { status: "online" },
      }),
      employee(GONE, "Old helper", {
        managedAgent: null,
        relayAgent: { status: "offline" },
      }),
    ],
    slots: [],
    names: {},
    currentPubkey: ME,
  });
  assert.deepEqual(summary(rows), ["member:Designer"]);
});

test("a chat with an older copy of a teammate keeps its history and says what it is", () => {
  const OLD_SALES = key("8");
  const rows = buildChatsTeamRows({
    chats: [chat("dm-old-sales", ME, OLD_SALES)],
    chatLabels: { "dm-old-sales": "Head of Sales" },
    members: [employee(SALES, "Head of Sales")],
    slots: [{ functionId: "sales", state: "filled", leadPubkey: SALES }],
    names: {},
    currentPubkey: ME,
  });
  assert.deepEqual(summary(rows), [
    "member:Head of Sales",
    "chat:Head of Sales (earlier chat):dm-old-sales",
  ]);
});

test("a chat with someone who is no longer on the team is not listed as the team", () => {
  // GUARD: `splitChatsTeamRows`. The menu used to list these chats under "Your team", so a
  // person who had been removed still looked like a teammate, and there was no way to take
  // the chat out.
  const LEFT = key("9");
  const rows = buildChatsTeamRows({
    chats: [chat("dm-sales", ME, SALES), chat("dm-left", ME, LEFT)],
    chatLabels: { "dm-sales": "Head of Sales", "dm-left": "Thandi" },
    members: [employee(SALES, "Head of Sales")],
    slots: [{ functionId: "sales", state: "filled", leadPubkey: SALES }],
    names: {},
    currentPubkey: ME,
  });
  const { team, others } = splitChatsTeamRows(rows);
  assert.deepEqual(summary(team), ["chat:Head of Sales:dm-sales"]);
  assert.deepEqual(summary(others), ["chat:Thandi:dm-left"]);
  // A teammate with no chat yet is the team too, never an "other chat".
  const noChat = splitChatsTeamRows(
    buildChatsTeamRows({
      chats: [],
      chatLabels: {},
      members: [employee(SALES, "Head of Sales")],
      slots: [{ functionId: "sales", state: "filled", leadPubkey: SALES }],
      names: {},
      currentPubkey: ME,
    }),
  );
  assert.deepEqual(summary(noChat.team), ["member:Head of Sales"]);
  assert.deepEqual(noChat.others, []);
});
