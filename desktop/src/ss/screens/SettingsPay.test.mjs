// admin/SettingsPay (P5-T20): percent rows in whole percent and basis points, the header total, hints from settings, disabled billing keys.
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
  JSON.parse(readFileSync(path.join(fixtures, "SettingsPay.json"), "utf8"));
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

async function show(props = {}, vm = fixture()) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { SettingsPayScreen } = await import("./SettingsPay.tsx");
  rtl.render(createElement(SettingsPayScreen, { vm, ...props }));
  return rtl.screen;
}
const pressed = (view, name) =>
  view.getByText(name).closest("button").getAttribute("aria-pressed");
const editing = () => ({ ...fixture(), unsaved: false });

test("the board's words: four cards, the header total, the hints and the read-only support line", async () => {
  const view = await show();
  for (const h of [
    "Entrepreneur commission",
    "A person for support",
    "Billing",
    "Clients who tell a friend",
  ])
    assert.ok(view.getByText(h), h);
  assert.ok(view.getByText("30% for all three"));
  assert.ok(view.getByText("After the offer was ignored for 72 hours"));
  assert.ok(view.getByText("After the preview was ignored for 72 hours"));
  assert.ok(view.getByText("A cycle runs from the 26th to the 25th"));
  assert.equal(
    view.getByLabelText("The client pays, on top of the plan").value,
    "R500",
  );
  assert.equal(
    view.getByLabelText("Entrepreneurs are paid on the").value,
    "Last",
  );
  assert.equal(view.getByLabelText("They earn").value, "30");
  assert.equal(pressed(view, "What the client joined on"), "true");
});

test("typing 10 in Brings the business in sends commission.step_bps.brought_in as 1000", async () => {
  const saves = [];
  const view = await show({
    vm: editing(),
    onChange: (c) => saves.push(c),
  });
  await type(view.getByLabelText("Brings the business in"), "12");
  assert.deepEqual(saves.at(-1), {
    key: "commission.step_bps.brought_in",
    value: 1200,
  });
  await type(view.getByLabelText("Brings the business in"), "10");
  assert.deepEqual(saves.at(-1), {
    key: "commission.step_bps.brought_in",
    value: 1000,
  });
});

test("the header is the sum of the three rows as typed, and follows an edit", async () => {
  const view = await show({ vm: editing() });
  await type(view.getByLabelText("Brings the business in"), "5");
  assert.ok(view.getByText("25% for all three"));
  await type(view.getByLabelText("Gets the owner to pay"), "7.5");
  assert.ok(view.getByText("22.5% for all three"));
  await type(view.getByLabelText("Gets the owner to pay"), "x");
  assert.ok(
    view.getByText("Not all three are set"),
    "a bad row gives no total",
  );
});

test("the hint under Gets the owner to pay comes from the setting, not from a fixed 72", async () => {
  const vm = fixture();
  vm.values["outreach.ignored_hours"] = 48;
  const view = await show({ vm });
  assert.ok(view.getByText("After the preview was ignored for 48 hours"));
  assert.equal(view.queryByText(/72 hours/), null);
});

test("the cycle hint follows the pay day as typed", async () => {
  const view = await show({ vm: editing() });
  await type(view.getByLabelText("Everyone pays on the"), "10");
  assert.ok(view.getByText("A cycle runs from the 11th to the 10th"));
  await type(view.getByLabelText("Everyone pays on the"), "28");
  assert.ok(view.getByText("A cycle runs from the 1st to the 28th"));
});

test("three edits enable Save, Undo restores all three, Save sends one call with exactly the three keys", async () => {
  const saves = [];
  const view = await show({
    vm: editing(),
    onSave: (changes) => {
      saves.push(changes);
    },
  });
  const edit = async () => {
    await click(view.getByText("The plan only"));
    await type(
      view.getByLabelText("The entrepreneur earns, for each client"),
      "R250.50",
    );
    await type(view.getByLabelText("Entrepreneurs are paid on the"), "15");
  };
  await edit();
  await click(view.getByText("Undo"));
  assert.equal(pressed(view, "What the client joined on"), "true");
  assert.equal(
    view.getByLabelText("The entrepreneur earns, for each client").value,
    "R200",
  );
  assert.equal(
    view.getByLabelText("Entrepreneurs are paid on the").value,
    "Last",
  );
  await edit();
  await click(view.getByText("Save changes"));
  await flush();
  assert.equal(saves.length, 1);
  assert.deepEqual(saves[0], [
    { key: "commission.base", value: "plan_only" },
    { key: "support.pay_cents", value: 25050 },
    { key: "payouts.day", value: 15 },
  ]);
});

test("choice rows send the stored words, the friend switch sends on and off", async () => {
  const saves = [];
  const view = await show({ vm: editing(), onChange: (c) => saves.push(c) });
  for (const [label, key, value] of [
    ["The plan only", "commission.base", "plan_only"],
    ["Never", "commission.upgrades", "never"],
    ["First month only", "commission.paid", "first_month_only"],
  ]) {
    await click(view.getByText(label));
    assert.deepEqual(saves.at(-1), { key, value }, label);
  }
  const switches = view.getAllByRole("switch");
  await click(switches.at(-1));
  assert.deepEqual(saves.at(-1), {
    key: "referrals.take_off_payments",
    value: false,
  });
});

test("the billing half is disabled while a Phase 3 or 4 key is missing, and never sent", async () => {
  const saves = [];
  const vm = editing();
  vm.values["billing.cycle_day"] = undefined;
  vm.values["billing.first_payment_part_month"] = undefined;
  vm.values["referrals.friend_bps"] = undefined;
  const view = await show({ vm, onSave: (c) => saves.push(c) });
  assert.ok(view.getByLabelText("Everyone pays on the").disabled);
  assert.ok(view.getByLabelText("They earn").disabled);
  assert.equal(view.getByLabelText("Brings the business in").disabled, false);
  assert.equal(
    view.queryByText(/A cycle runs from/),
    null,
    "no hint without the setting",
  );
  await type(view.getByLabelText("Brings the business in"), "11");
  await click(view.getByText("Save changes"));
  await flush();
  assert.deepEqual(saves[0], [
    { key: "commission.step_bps.brought_in", value: 1100 },
  ]);
});

test("a 403 shows the page read only with no Save bar", async () => {
  const view = await show({
    vm: editing(),
    onSave: () =>
      Promise.reject(Object.assign(new Error("no"), { status: 403 })),
  });
  await type(view.getByLabelText("Brings the business in"), "11");
  await click(view.getByText("Save changes"));
  await flush();
  assert.equal(view.queryByText("Save changes"), null);
  assert.ok(view.getByLabelText("Brings the business in").readOnly);
});

test("101 percent and a bad amount show the error and block Save", async () => {
  const saves = [];
  const view = await show({ vm: editing(), onSave: (c) => saves.push(c) });
  await type(view.getByLabelText("Brings the business in"), "101");
  assert.ok(view.getByText("Use a whole number from 0 to 100."));
  await type(
    view.getByLabelText("The client pays, on top of the plan"),
    "five hundred",
  );
  assert.ok(view.getByText("Write an amount in rand, for example R200."));
  await click(view.getByText("Save changes"));
  assert.equal(saves.length, 0);
});
