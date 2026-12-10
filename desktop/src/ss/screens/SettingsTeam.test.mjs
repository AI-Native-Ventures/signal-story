// admin/SettingsTeam (P5-T20): the shared settings form: draft, Undo, one batch of only the changed keys, ranges, read only.
// admin/Payouts (P5-T19): totals from the run, never summed on screen; the approve button through its states (not ready, ready,
// approved, paid); a person with no bank; who may approve; the statement; earlier runs.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});
before(() => {
  Object.assign(globalThis, {
    document: dom.window.document,
    HTMLElement: dom.window.HTMLElement,
    IS_REACT_ACT_ENVIRONMENT: true,
    window: dom.window,
  });
});
afterEach(async () => {
  const { cleanup } = await import("@testing-library/react");
  cleanup();
});
after(() => dom.window.close());

const fixtures = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../../../../ui-refs/fixtures/admin",
);
const fixture = () =>
  JSON.parse(readFileSync(path.join(fixtures, "SettingsTeam.json"), "utf8"));
const flush = async () => {
  const { act } = await import("@testing-library/react");
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
};
const click = async (el) => {
  const { act, fireEvent } = await import("@testing-library/react");
  await act(async () => {
    fireEvent.click(el);
  });
};
const type = async (el, text) => {
  const { act, fireEvent } = await import("@testing-library/react");
  await act(async () => {
    fireEvent.change(el, { target: { value: text } });
  });
};
const blocked = (el) => el.getAttribute("aria-disabled") === "true";

async function show(props = {}, vm = fixture()) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { SettingsTeamScreen } = await import("./SettingsTeam.tsx");
  rtl.render(createElement(SettingsTeamScreen, { vm, ...props }));
  return rtl.screen;
}
const pressed = (view, name) =>
  view.getByText(name).closest("button").getAttribute("aria-pressed");

test("the board's words: five cards, the stored words as pills, the agreement facts", async () => {
  const view = await show();
  for (const h of [
    "Joining",
    "Pausing",
    "Leaving",
    "Bringing in other entrepreneurs",
    "Agreement",
  ])
    assert.ok(view.getByText(h), h);
  assert.equal(pressed(view, "Anyone"), "true");
  assert.equal(pressed(view, "Invited people only"), "false");
  assert.equal(pressed(view, "Nothing for those days"), "true");
  assert.ok(view.getByText("Version 2"));
  assert.ok(view.getByText("3 of 4"));
  assert.ok(view.getByText("Their own phone and airtime"));
  assert.ok(view.getByText("You have changes that are not saved."));
});

test("editing three rows, Undo puts all three back, Save sends ONE call with exactly the three changed keys", async () => {
  const saves = [];
  const view = await show({
    vm: { ...fixture(), unsaved: false },
    onSave: (changes) => {
      saves.push(changes);
    },
  });
  assert.equal(view.queryByText("Save changes"), null, "no bar before an edit");
  await click(view.getByText("Invited people only"));
  await click(view.getByText("As normal"));
  await type(view.getByLabelText("Most active at once"), "8");
  assert.ok(view.getByText("Save changes"));
  await click(view.getByText("Undo"));
  assert.equal(pressed(view, "Anyone"), "true");
  assert.equal(pressed(view, "Nothing for those days"), "true");
  assert.equal(view.getByLabelText("Most active at once").value, "6");
  assert.equal(
    view.queryByText("Save changes"),
    null,
    "Undo puts the bar away",
  );
  await click(view.getByText("Invited people only"));
  await click(view.getByText("As normal"));
  await type(view.getByLabelText("Most active at once"), "8");
  await click(view.getByText("Save changes"));
  await flush();
  assert.equal(saves.length, 1, "one request");
  assert.deepEqual(saves[0], [
    { key: "apply.who_can_apply", value: "invited" },
    { key: "entrepreneurs.max_active", value: 8 },
    { key: "entrepreneurs.break_pay", value: "normal" },
  ]);
});

// Every choice row, both ways: the stored words the server keeps. Round one starts from the board and clicks the other pill of each
// row; round two starts from those other words and clicks back. Each goes through Save and the one onSave payload.
const CHOICES = [
  ["apply.who_can_apply", "anyone", "Anyone", "invited", "Invited people only"],
  [
    "entrepreneurs.approval_by",
    "admin",
    "You",
    "agent_clear",
    "An agent, for the clear ones",
  ],
  [
    "entrepreneurs.break_pay",
    "nothing",
    "Nothing for those days",
    "normal",
    "As normal",
  ],
  [
    "entrepreneurs.cover_paid_when",
    "work_days",
    "Only on days they did work",
    "every_day",
    "Every day",
  ],
  [
    "entrepreneurs.cover_pays",
    "absent_earns",
    "What the absent person earns on that client",
    "support_only",
    "Support pay only",
  ],
  [
    "entrepreneurs.leave_commission",
    "stops",
    "Stops at once",
    "carries_on",
    "Carries on",
  ],
  [
    "entrepreneurs.leave_clients_to",
    "another",
    "Another entrepreneur",
    "success",
    "Success",
  ],
];

const PAGE_ORDER = [
  "apply.who_can_apply",
  "entrepreneurs.approval_by",
  "entrepreneurs.break_pay",
  "entrepreneurs.cover_paid_when",
  "entrepreneurs.cover_pays",
  "entrepreneurs.leave_commission",
  "entrepreneurs.leave_clients_to",
];
const order = (key) => PAGE_ORDER.indexOf(key);

async function saveByClicking(startWith, clickLabel) {
  const saves = [];
  const vm = { ...fixture(), unsaved: false };
  vm.values = { ...vm.values, ...startWith };
  const view = await show({
    vm,
    onSave: (changes) => {
      saves.push(changes);
    },
  });
  for (const label of clickLabel) await click(view.getByText(label));
  await click(view.getByText("Save changes"));
  await flush();
  assert.equal(saves.length, 1, "one request");
  (await import("@testing-library/react")).cleanup();
  return saves[0];
}

test("every choice row sends its stored word through Save: anyone, invited, nothing, normal, work_days, every_day, stops, carries_on, another, success (and admin, agent_clear, absent_earns, support_only)", async () => {
  const forward = await saveByClicking(
    {},
    CHOICES.map((c) => c[4]),
  );
  assert.deepEqual(
    forward,
    CHOICES.map((c) => ({ key: c[0], value: c[3] })).sort(
      (x, y) => order(x.key) - order(y.key),
    ),
  );
  const back = await saveByClicking(
    Object.fromEntries(CHOICES.map((c) => [c[0], c[3]])),
    CHOICES.map((c) => c[2]),
  );
  assert.deepEqual(
    back,
    CHOICES.map((c) => ({ key: c[0], value: c[1] })).sort(
      (x, y) => order(x.key) - order(y.key),
    ),
  );
  const words = new Set([...forward, ...back].map((c) => c.value));
  for (const word of [
    "anyone",
    "invited",
    "nothing",
    "normal",
    "work_days",
    "every_day",
    "stops",
    "carries_on",
    "another",
    "success",
  ])
    assert.ok(words.has(word), `${word} was sent`);
});

test("Most active at once: 0 and 101 show the error and block Save, 6 clears it", async () => {
  const saves = [];
  const view = await show({
    vm: { ...fixture(), unsaved: false },
    onSave: (changes) => saves.push(changes),
  });
  const field = view.getByLabelText("Most active at once");
  await type(field, "0");
  assert.ok(view.getByText("Use a whole number from 1 to 100."));
  assert.ok(blocked(view.getByText("Save changes").closest("button, a")));
  await click(view.getByText("Save changes"));
  assert.equal(saves.length, 0, "an out of range value is not sent");
  await type(field, "101");
  assert.ok(view.getByText("Use a whole number from 1 to 100."));
  await type(field, "6");
  assert.equal(view.queryByText("Use a whole number from 1 to 100."), null);
});

test("Reward is rand on screen and cents when sent", async () => {
  const saves = [];
  const view = await show({
    vm: { ...fixture(), unsaved: false },
    onChange: (change) => saves.push(change),
  });
  assert.equal(view.getByLabelText("Reward").value, "R0");
  await type(view.getByLabelText("Reward"), "R150");
  assert.deepEqual(saves.at(-1), {
    key: "entrepreneurs.recruiting_reward",
    value: 15000,
  });
});

test("Allowed is a switch that sends on and off", async () => {
  const saves = [];
  const view = await show({
    vm: { ...fixture(), unsaved: false },
    onChange: (change) => saves.push(change),
  });
  await click(view.getByRole("switch"));
  assert.deepEqual(saves.at(-1), {
    key: "entrepreneurs.recruiting",
    value: false,
  });
});

test("a 403 on Save shows the page read only with no Save bar", async () => {
  const view = await show({
    vm: { ...fixture(), unsaved: false },
    onSave: () =>
      Promise.reject(Object.assign(new Error("no"), { status: 403 })),
  });
  await click(view.getByText("Invited people only"));
  await click(view.getByText("Save changes"));
  await flush();
  assert.equal(view.queryByText("Save changes"), null);
  assert.ok(view.getByLabelText("Most active at once").readOnly);
  assert.ok(blocked(view.getByText("Invited people only").closest("button")));
  await click(view.getByText("Anyone"));
  assert.equal(
    pressed(view, "Invited people only"),
    "true",
    "a locked pill does not change",
  );
});

test("a person who may only look gets no bar and nothing to change", async () => {
  const view = await show({ vm: { ...fixture(), readOnly: true } });
  assert.equal(view.queryByText("Save changes"), null);
  assert.ok(view.getByLabelText("Trial calls before the full queue").readOnly);
});

test("a refused Save keeps the edits and the bar says it was not saved", async () => {
  const view = await show({
    vm: { ...fixture(), unsaved: false },
    onSave: () => Promise.reject(new Error("down")),
  });
  await click(view.getByText("Invited people only"));
  await click(view.getByText("Save changes"));
  await flush();
  assert.ok(view.getByText("Save changes"), "the bar stays");
  assert.equal(pressed(view, "Invited people only"), "true", "the edit stays");
});

test("Edit the agreement and Ask everyone to sign again are drawn and open nothing", async () => {
  const view = await show();
  const before = document.body.innerHTML;
  await click(view.getByText("Edit the agreement"));
  await click(view.getByText("Ask everyone to sign again"));
  assert.equal(document.body.innerHTML, before);
});

test("a setting the server has not sent leaves its row disabled", async () => {
  const vm = fixture();
  vm.values["entrepreneurs.trial_calls"] = undefined;
  const view = await show({ vm });
  assert.ok(view.getByLabelText("Trial calls before the full queue").disabled);
});
