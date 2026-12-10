import assert from "node:assert/strict";
import test from "node:test";

import {
  parseWhatsAppAccountIds,
  parseWhatsAppAddResults,
  parseWhatsAppAvailableAccounts,
  parseWhatsAppNumbers,
  summariseWhatsAppNumbers,
  whatsappCapTotal,
  whatsappCompanyNoticesApply,
  whatsappHasPerNumberCaps,
  whatsappNumberTodayLabel,
  whatsappTemplateSendable,
  whatsappAccountLookupMessage,
  whatsappFromNumberPlaceholder,
  whatsappNumberChip,
  whatsappNumberState,
  whatsappPausedPillLabel,
  whatsappSendsFromLabel,
  whatsappTemplatesResultLine,
} from "./whatsappNumbers.ts";
import {
  parseWhatsAppContact,
  parseWhatsAppStatus,
  parseWhatsAppTemplate,
} from "./whatsappOutreachModels.ts";
import { contactWithThreadDetails } from "./whatsappOutreachContactState.ts";

const singletons = {
  connected: true,
  connectionId: "conn-1",
  displayPhoneNumber: "+27 21 555 0101",
  verifiedName: "Horizon Labs",
  quality: "green",
  phoneStatus: "CONNECTED",
  newChatsSentToday: 12,
  sendingPaused: false,
  ownerPaused: false,
  pauseReason: null,
};

function number(overrides = {}) {
  return {
    connectionId: "conn-1",
    displayPhoneNumber: "+27 21 555 0102",
    verifiedName: "Signal Story",
    wabaId: "waba-2",
    quality: "GREEN",
    phoneStatus: "CONNECTED",
    sending: true,
    pauseReason: null,
    pauseDetail: null,
    newChatsSentToday: 38,
    ...overrides,
  };
}

function statusWith(extra = {}) {
  return {
    connected: true,
    connectionId: "conn-1",
    displayPhoneNumber: "+27 21 555 0101",
    verifiedName: "Horizon Labs",
    quality: "GREEN",
    phoneStatus: "CONNECTED",
    dailyNewChatCap: 500,
    newChatsSentToday: 146,
    sendingPaused: false,
    pauseReason: null,
    ownerPaused: false,
    issues: [],
    templates: [],
    ...extra,
  };
}

test("numbers parse from the relay in order, with Meta's quality words lowered", () => {
  const parsed = parseWhatsAppNumbers(
    [
      number({
        connectionId: "a",
        quality: "RED",
        sending: false,
        pauseReason: "meta",
      }),
      number({ connectionId: "b", quality: null }),
    ],
    singletons,
  );
  assert.equal(parsed.reported, true);
  assert.deepEqual(
    parsed.numbers.map((entry) => [
      entry.connectionId,
      entry.quality,
      entry.pauseReason,
    ]),
    [
      ["a", "red", "meta"],
      ["b", null, null],
    ],
  );
});

test("a relay without numbers reads as one number from the status singletons", () => {
  const parsed = parseWhatsAppNumbers(undefined, singletons);
  assert.equal(parsed.reported, false);
  assert.equal(parsed.numbers.length, 1);
  assert.equal(parsed.numbers[0].connectionId, "conn-1");
  assert.equal(parsed.numbers[0].displayPhoneNumber, "+27 21 555 0101");
  assert.equal(parsed.numbers[0].sending, true);
  assert.equal(parsed.numbers[0].newChatsSentToday, 12);
});

test("the synthesised number carries the old relay's pause as a reason", () => {
  const owner = parseWhatsAppNumbers(undefined, {
    ...singletons,
    sendingPaused: true,
    ownerPaused: true,
    pauseReason: "owner paused",
  }).numbers[0];
  assert.deepEqual([owner.sending, owner.pauseReason], [false, "owner"]);
  const red = parseWhatsAppNumbers(undefined, {
    ...singletons,
    quality: "red",
    sendingPaused: true,
  }).numbers[0];
  assert.equal(red.pauseReason, "quality");
  const meta = parseWhatsAppNumbers(undefined, {
    ...singletons,
    sendingPaused: true,
  }).numbers[0];
  assert.equal(meta.pauseReason, "meta");
});

test("a disconnected company has no numbers, and an empty list while connected falls back", () => {
  assert.deepEqual(
    parseWhatsAppNumbers(undefined, { ...singletons, connected: false })
      .numbers,
    [],
  );
  const fallback = parseWhatsAppNumbers([], singletons);
  assert.equal(fallback.numbers.length, 1);
  assert.equal(fallback.reported, false);
});

test("a malformed number is refused rather than shown wrong", () => {
  assert.throws(() => parseWhatsAppNumbers([{ connectionId: 4 }], singletons));
  assert.throws(() =>
    parseWhatsAppNumbers([number({ sending: "yes" })], singletons),
  );
  assert.throws(() =>
    parseWhatsAppNumbers([number({ newChatsSentToday: "many" })], singletons),
  );
});

test("an unfamiliar pause reason reads as a plain pause, not an error", () => {
  const [entry] = parseWhatsAppNumbers(
    [number({ sending: false, pauseReason: "future_reason" })],
    singletons,
  ).numbers;
  assert.equal(entry.pauseReason, null);
  assert.deepEqual(whatsappNumberChip(whatsappNumberState(entry, false)), {
    label: "Paused",
    tone: "muted",
  });
});

test("status quality UNKNOWN or anything odd is null instead of throwing", () => {
  for (const quality of ["UNKNOWN", "weird", 7, {}]) {
    assert.equal(parseWhatsAppStatus(statusWith({ quality })).quality, null);
  }
  assert.equal(
    parseWhatsAppStatus(statusWith({ quality: "RED" })).quality,
    "red",
  );
  assert.equal(
    parseWhatsAppStatus(statusWith({ quality: "green" })).quality,
    "green",
  );
  assert.equal(
    parseWhatsAppStatus(statusWith({ quality: undefined })).quality,
    null,
  );
});

test("the status parser keeps the numbers and flags an older relay's synthesised one", () => {
  const modern = parseWhatsAppStatus(
    statusWith({ numbers: [number(), number({ connectionId: "b" })] }),
  );
  assert.equal(modern.numbersReported, true);
  assert.equal(modern.numbers.length, 2);
  const old = parseWhatsAppStatus(statusWith());
  assert.equal(old.numbersReported, false);
  assert.equal(old.numbers.length, 1);
  assert.equal(old.numbers[0].displayPhoneNumber, "+27 21 555 0101");
});

test("the status parser stays strict about the rest of a number", () => {
  assert.throws(() =>
    parseWhatsAppStatus(
      statusWith({ numbers: [number({ connectionId: null })] }),
    ),
  );
});

test("chips say Sending, Paused by Meta, Paused by you or Quality low", () => {
  const chip = (overrides, ownerPaused = false) =>
    whatsappNumberChip(whatsappNumberState(number(overrides), ownerPaused))
      .label;
  assert.equal(chip({}), "Sending");
  assert.equal(chip({ sending: false, pauseReason: "meta" }), "Paused by Meta");
  assert.equal(chip({ sending: false, pauseReason: "owner" }), "Paused by you");
  assert.equal(chip({ sending: false, pauseReason: "quality" }), "Quality low");
  assert.equal(chip({ sending: false, pauseReason: "token" }), "Key expired");
});

test("Pause all folds into every number, but a Meta stop keeps its own reason", () => {
  assert.equal(
    whatsappNumberChip(whatsappNumberState(number(), true)).label,
    "Paused by you",
  );
  assert.equal(
    whatsappNumberChip(
      whatsappNumberState(
        number({ sending: false, pauseReason: "meta" }),
        true,
      ),
    ).label,
    "Paused by Meta",
  );
});

test("the pill speaks only when some numbers are paused and some still send", () => {
  const sending = number({ connectionId: "a" });
  const paused = number({
    connectionId: "b",
    sending: false,
    pauseReason: "meta",
  });
  assert.equal(
    summariseWhatsAppNumbers([sending, sending], false).partlyPaused,
    false,
  );
  assert.equal(
    summariseWhatsAppNumbers([paused, paused], false).partlyPaused,
    false,
  );
  const mixed = summariseWhatsAppNumbers([sending, paused], false);
  assert.equal(mixed.partlyPaused, true);
  assert.deepEqual(
    [mixed.total, mixed.sendingCount, mixed.paused.length],
    [2, 1, 1],
  );
  assert.equal(
    summariseWhatsAppNumbers([sending, paused], true).partlyPaused,
    false,
  );
  assert.equal(whatsappPausedPillLabel(1), "1 number paused");
  assert.equal(whatsappPausedPillLabel(3), "3 numbers paused");
});

test("the composer names the number only when there are several", () => {
  assert.equal(
    whatsappFromNumberPlaceholder("Lwazi", "+27 21 555 0102", 5),
    "Message Lwazi from +27 21 555 0102",
  );
  assert.equal(
    whatsappFromNumberPlaceholder("Lwazi", "+27 21 555 0102", 1),
    null,
  );
  assert.equal(whatsappFromNumberPlaceholder("Lwazi", null, 5), null);
});

test("batches say Sends from N numbers with several, the one number otherwise", () => {
  const list = [number({ connectionId: "a" }), number({ connectionId: "b" })];
  assert.equal(
    whatsappSendsFromLabel(list, "+27 21 555 0101"),
    "Sends from 2 numbers",
  );
  assert.equal(
    whatsappSendsFromLabel([list[0]], "+27 21 555 0101"),
    "Sends from +27 21 555 0102",
  );
  assert.equal(
    whatsappSendsFromLabel([], "+27 21 555 0101"),
    "Sends from +27 21 555 0101",
  );
  assert.equal(whatsappSendsFromLabel([], null), null);
});

test("contacts keep numberId and fromNumber, null on an older relay, and the thread wins", () => {
  const base = {
    waId: "27725551188",
    e164: "+27 72 555 1188",
    windowOpen: true,
    optedOut: false,
    paused: false,
    unanswered: false,
  };
  const old = parseWhatsAppContact(base);
  assert.deepEqual([old.numberId, old.fromNumber], [null, null]);
  const modern = parseWhatsAppContact({
    ...base,
    numberId: "conn-2",
    fromNumber: "+27 21 555 0102",
  });
  assert.deepEqual(
    [modern.numberId, modern.fromNumber],
    ["conn-2", "+27 21 555 0102"],
  );
  const moved = contactWithThreadDetails(
    modern,
    { ...modern, numberId: "conn-3", fromNumber: "+27 21 555 0103" },
    null,
  );
  assert.equal(moved.fromNumber, "+27 21 555 0103");
  assert.equal(
    contactWithThreadDetails(modern, undefined, null).fromNumber,
    "+27 21 555 0102",
  );
});

test("available accounts parse with ready, in-Signal Story and unready numbers", () => {
  const accounts = parseWhatsAppAvailableAccounts({
    accounts: [
      {
        wabaId: "w1",
        numbers: [
          {
            phoneNumberId: "p1",
            displayPhoneNumber: "+27 21 555 0102",
            verifiedName: "Signal Story",
            quality: "GREEN",
            status: "CONNECTED",
            ready: true,
            connectionId: null,
          },
          {
            phoneNumberId: "p2",
            displayPhoneNumber: "+27 21 555 0101",
            verifiedName: null,
            quality: "UNKNOWN",
            status: "PENDING",
            ready: false,
            connectionId: "c2",
          },
        ],
      },
    ],
  });
  assert.equal(accounts[0].numbers[0].ready, true);
  assert.equal(accounts[0].numbers[1].quality, null);
  assert.equal(accounts[0].numbers[1].connectionId, "c2");
  assert.throws(() => parseWhatsAppAvailableAccounts({}));
  assert.throws(() =>
    parseWhatsAppAvailableAccounts({
      accounts: [{ wabaId: "w", numbers: [{}] }],
    }),
  );
});

test("add results keep each number's own outcome", () => {
  const results = parseWhatsAppAddResults({
    results: [
      { phoneNumberId: "p1", ok: true, connectionId: "c1" },
      { phoneNumberId: "p2", ok: false, code: "x", message: "Meta said no." },
    ],
  });
  assert.deepEqual(
    results.map((entry) => entry.ok),
    [true, false],
  );
  assert.equal(results[1].message, "Meta said no.");
  assert.throws(() =>
    parseWhatsAppAddResults({ results: [{ phoneNumberId: "p" }] }),
  );
});

test("an account Signal Story's key cannot see is explained in plain words", () => {
  const text = whatsappAccountLookupMessage("whatsapp_waba_not_visible", "raw");
  assert.match(text, /cannot see that WhatsApp account/u);
  assert.match(text, /Meta Business Settings/u);
  assert.equal(
    whatsappAccountLookupMessage("other", "Meta is down."),
    "Meta is down.",
  );
  assert.equal(/[–—]/u.test(text), false);
});

test("a payment pause reads Add a card in Meta, and a sending number with no templates says so", () => {
  const [paused, bare, fine, unknown] = parseWhatsAppNumbers(
    [
      number({
        connectionId: "a",
        sending: false,
        pauseReason: "payment",
        templatesApproved: 0,
      }),
      number({ connectionId: "b", templatesApproved: 0 }),
      number({ connectionId: "c", templatesApproved: 12 }),
      number({ connectionId: "d" }),
    ],
    singletons,
  ).numbers;
  const chip = (entry) =>
    whatsappNumberChip(
      whatsappNumberState(entry, false),
      entry.templatesApproved,
    );
  assert.deepEqual(chip(paused), { label: "Add a card in Meta", tone: "red" });
  assert.deepEqual(chip(bare), { label: "No templates yet", tone: "yellow" });
  assert.equal(chip(fine).label, "Sending");
  // An older relay does not say how many templates, so nothing is claimed.
  assert.equal(unknown.templatesApproved, null);
  assert.equal(chip(unknown).label, "Sending");
  assert.equal(
    parseWhatsAppNumbers(undefined, singletons).numbers[0].templatesApproved,
    null,
  );
});

test("a number that is paused is not also told it has no templates", () => {
  const [entry] = parseWhatsAppNumbers(
    [number({ sending: false, pauseReason: "owner", templatesApproved: 0 })],
    singletons,
  ).numbers;
  assert.equal(
    whatsappNumberChip(
      whatsappNumberState(entry, false),
      entry.templatesApproved,
    ).label,
    "Paused by you",
  );
});

test("account ids split on spaces, commas, semicolons and new lines, once each", () => {
  assert.deepEqual(parseWhatsAppAccountIds("111, 222\n333 444;555\n\n111"), {
    ids: ["111", "222", "333", "444", "555"],
    invalid: [],
  });
  assert.deepEqual(parseWhatsAppAccountIds("12 ab 3x"), {
    ids: ["12"],
    invalid: ["ab", "3x"],
  });
  assert.deepEqual(parseWhatsAppAccountIds("  \n "), { ids: [], invalid: [] });
});

test("each add result reads as one line about its templates", () => {
  const line = (templatesCopied, templatesFailed) =>
    whatsappTemplatesResultLine({ templatesCopied, templatesFailed });
  assert.equal(line(6, 0), "6 templates copied");
  assert.equal(line(1, 0), "1 template copied");
  assert.equal(line(10, 2), "10 templates copied, 2 could not be copied");
  assert.equal(line(0, 3), "3 templates could not be copied");
  assert.equal(line(0, 0), "Connected");
  assert.equal(line(null, null), "Connected");
  const [result] = parseWhatsAppAddResults({
    results: [
      { phoneNumberId: "p", ok: true, templatesCopied: 6, templatesFailed: 0 },
    ],
  });
  assert.deepEqual([result.templatesCopied, result.templatesFailed], [6, 0]);
  const [old] = parseWhatsAppAddResults({
    results: [{ phoneNumberId: "p", ok: true }],
  });
  assert.deepEqual([old.templatesCopied, old.templatesFailed], [null, null]);
});

test("a number's own cap and what is left parse, and read null from a relay with one company cap", () => {
  const [capped, plain] = parseWhatsAppNumbers(
    [
      number({
        connectionId: "a",
        dailyNewChatCap: 100,
        newChatsLeftToday: 62,
      }),
      number({ connectionId: "b" }),
    ],
    singletons,
  ).numbers;
  assert.deepEqual(
    [capped.dailyNewChatCap, capped.newChatsLeftToday],
    [100, 62],
  );
  assert.deepEqual(
    [plain.dailyNewChatCap, plain.newChatsLeftToday],
    [null, null],
  );
  assert.equal(
    parseWhatsAppNumbers(undefined, singletons).numbers[0].dailyNewChatCap,
    null,
  );
});

test("per-number caps are in force only when the relay reports them for every number", () => {
  const withCap = (extra) => parseWhatsAppNumbers(extra, singletons);
  const both = withCap([
    number({ connectionId: "a", dailyNewChatCap: 100, newChatsLeftToday: 1 }),
    number({ connectionId: "b", dailyNewChatCap: 30, newChatsLeftToday: 1 }),
  ]);
  assert.equal(whatsappHasPerNumberCaps(both.numbers, both.reported), true);
  assert.equal(whatsappCapTotal(both.numbers), 130);
  const mixed = withCap([
    number({ connectionId: "a", dailyNewChatCap: 100 }),
    number({ connectionId: "b" }),
  ]);
  assert.equal(whatsappHasPerNumberCaps(mixed.numbers, mixed.reported), false);
  const old = withCap(undefined);
  assert.equal(whatsappHasPerNumberCaps(old.numbers, old.reported), false);
  assert.equal(whatsappHasPerNumberCaps([], true), false);
});

test("a row says 12 of 30 today with its own cap and 12 today without", () => {
  assert.equal(
    whatsappNumberTodayLabel({ newChatsSentToday: 12, dailyNewChatCap: 30 }),
    "12 of 30 today",
  );
  assert.equal(
    whatsappNumberTodayLabel({ newChatsSentToday: 0, dailyNewChatCap: 100 }),
    "0 of 100 today",
  );
  assert.equal(
    whatsappNumberTodayLabel({ newChatsSentToday: 12, dailyNewChatCap: null }),
    "12 today",
  );
});

test("a company stop notice shows only when no number can send, and always on an older relay", () => {
  const sending = number({ connectionId: "a" });
  const stopped = number({
    connectionId: "b",
    sending: false,
    pauseReason: "quality",
  });
  const status = (numbers, numbersReported) => ({
    numbers: parseWhatsAppNumbers(numbers, singletons).numbers,
    numbersReported,
  });
  assert.equal(
    whatsappCompanyNoticesApply(status([sending, stopped], true)),
    false,
  );
  assert.equal(
    whatsappCompanyNoticesApply(status([stopped, stopped], true)),
    true,
  );
  assert.equal(whatsappCompanyNoticesApply(status([stopped], true)), true);
  // No list from the relay: today's one notice stands.
  assert.equal(whatsappCompanyNoticesApply(status(undefined, false)), true);
});

test("a template is offered only where it is approved on the sending number", () => {
  const numbers = parseWhatsAppNumbers(
    [
      number({ connectionId: "a" }),
      number({ connectionId: "b" }),
      number({ connectionId: "c", sending: false, pauseReason: "payment" }),
    ],
    singletons,
  ).numbers;
  const template = (statuses, status = "APPROVED") => ({
    status,
    numbers:
      statuses &&
      Object.entries(statuses).map(([connectionId, st]) => ({
        connectionId,
        status: st,
      })),
  });
  const onB = template({ a: "PENDING", b: "APPROVED", c: "APPROVED" });
  // The chat's own number decides.
  assert.equal(whatsappTemplateSendable(onB, numbers, "b"), true);
  assert.equal(whatsappTemplateSendable(onB, numbers, "a"), false);
  // No number known: approved on at least one number that CAN send.
  assert.equal(whatsappTemplateSendable(onB, numbers, null), true);
  const onlyPaused = template({ a: "PENDING", b: "REJECTED", c: "APPROVED" });
  assert.equal(whatsappTemplateSendable(onlyPaused, numbers, null), false);
  // A contact number the company no longer has falls back to any sending number.
  assert.equal(whatsappTemplateSendable(onB, numbers, "gone"), true);
  // An older relay gives no per-number status, so the template's own status stands.
  assert.equal(whatsappTemplateSendable(template(null), numbers, "a"), true);
  assert.equal(
    whatsappTemplateSendable(template(null, "PENDING"), numbers, null),
    false,
  );
});

test("a template keeps its per-number status and reads null from an older relay", () => {
  const base = {
    title: "Built a site",
    name: "hl_vb",
    titleCustom: true,
    language: "en",
    category: "MARKETING",
    status: "APPROVED",
    body: "Hi",
    slots: 0,
  };
  const merged = parseWhatsAppTemplate({
    ...base,
    numbers: [{ connectionId: "a", status: "APPROVED" }, { nope: 1 }],
  });
  assert.deepEqual(merged.numbers, [{ connectionId: "a", status: "APPROVED" }]);
  assert.equal(parseWhatsAppTemplate(base).numbers, null);
});
