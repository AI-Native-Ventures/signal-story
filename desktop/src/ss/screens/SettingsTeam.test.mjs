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

test("every choice row sends the stored word", async () => {
  const saves = [];
  const view = await show({
    vm: { ...fixture(), unsaved: false },
    onChange: (change) => saves.push(change),
  });
  for (const [label, key, value] of [
    ["Invited people only", "apply.who_can_apply", "invited"],
    [
      "An agent, for the clear ones",
      "entrepreneurs.approval_by",
      "agent_clear",
    ],
    ["As normal", "entrepreneurs.break_pay", "normal"],
    ["Every day", "entrepreneurs.cover_paid_when", "every_day"],
    ["Support pay only", "entrepreneurs.cover_pays", "support_only"],
    ["Carries on", "entrepreneurs.leave_commission", "carries_on"],
    ["Success", "entrepreneurs.leave_clients_to", "success"],
  ]) {
    await click(view.getByText(label));
    assert.deepEqual(saves.at(-1), { key, value }, label);
  }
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
