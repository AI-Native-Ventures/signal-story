// P3-T43: the behaviour the brief pins for Settings, Plans and prices (admin/Settings). The board itself is checked pixel
// for pixel by `pnpm -C desktop test:screens --grep "admin/Settings$"`; this file drives the screen in a DOM: the unsaved bar,
// Undo, the one patch Save sends (by setting key, money in cents), the price checks and the refusals a save can meet.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixture = JSON.parse(
  readFileSync(
    path.resolve(here, "../../../../ui-refs/fixtures/admin/Settings.json"),
    "utf8",
  ),
);

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

let rtl;
let React;
let SettingsPlansScreen;
let SettingsSaveError;

before(async () => {
  Object.assign(globalThis, {
    document: dom.window.document,
    HTMLElement: dom.window.HTMLElement,
    IS_REACT_ACT_ENVIRONMENT: true,
    window: dom.window,
  });
  rtl = await import("@testing-library/react");
  React = await import("react");
  ({ SettingsPlansScreen } = await import("./SettingsPlans.tsx"));
  ({ SettingsSaveError } = await import("./settingsSave.ts"));
});

afterEach(() => rtl.cleanup());
after(() => dom.window.close());

const calm = { ...fixture, unsaved: false };
const screen = (props = {}, vm = calm) =>
  rtl.render(React.createElement(SettingsPlansScreen, { vm, ...props }));

const BAR = "You have changes that are not saved.";
const type = (el, value) => rtl.fireEvent.change(el, { target: { value } });
const click = (el) =>
  rtl.act(async () => {
    rtl.fireEvent.click(el);
  });
const isBlocked = (el) => el.getAttribute("aria-disabled") === "true";
const absent = (found, message) =>
  assert.ok(found === null, message ?? "expected no element");
const price1 = (view) =>
  view.getByLabelText(/^Price a month for Website and 3/);
const price2 = (view) =>
  view.getByLabelText(/^Price a month for Website, daily/);
const saveButton = (view) =>
  view.getByText("Save changes").closest("button, a");

test("prices are stored in cents and drawn as rand: 150000 reads R1,500", () => {
  const view = screen();
  assert.equal(price1(view).value, "R500");
  assert.equal(price2(view).value, "R1,500");
  assert.equal(
    view.getByLabelText("Price to buy the website when cancelling, in rand")
      .value,
    "R5,000",
  );
  assert.equal(view.getByLabelText("Setup fee, in rand").value, "R0");
  assert.ok(view.getByText("38 clients on this plan"));
  assert.ok(view.getByText("4 clients on this plan"));
});

test("the bar: R500 to R550 shows it, Undo restores and hides it, Save sends exactly the one changed key", async () => {
  const saves = [];
  let undos = 0;
  const view = screen({
    onSave: (patch) => saves.push(patch),
    onUndo: () => undos++,
  });
  absent(view.queryByText(BAR), "no bar before an edit");
  type(price1(view), "R550");
  assert.ok(view.getByText(BAR));
  rtl.fireEvent.click(view.getByText("Undo"));
  assert.equal(undos, 1);
  absent(view.queryByText(BAR));
  assert.equal(price1(view).value, "R500");

  type(price1(view), "R550");
  await click(view.getByText("Save changes"));
  assert.equal(saves.length, 1);
  assert.deepEqual(saves[0], { "plans.plan1.price_cents": 55000 });
  absent(view.queryByText(BAR), "Save hides the bar");
});

test("the bar: an edit typed back to the saved value hides it", () => {
  const view = screen();
  type(price1(view), "R550");
  assert.ok(view.getByText(BAR));
  type(price1(view), "R500");
  absent(view.queryByText(BAR));
});

test("a price that is not a whole amount of rand shows an error and keeps Save disabled", async () => {
  const saves = [];
  const view = screen({ onSave: (patch) => saves.push(patch) });
  for (const bad of ["lots", "", "R0", "R550.50", "-5"]) {
    type(price1(view), bad);
    assert.ok(
      view.getByText("Write a price in whole rand above R0, for example R550."),
      `error for "${bad}"`,
    );
    assert.equal(price1(view).getAttribute("aria-invalid"), "true");
    assert.ok(isBlocked(saveButton(view)), `Save blocked for "${bad}"`);
    await click(saveButton(view));
  }
  assert.equal(saves.length, 0, "an invalid price is never sent");
  type(price1(view), "R550");
  absent(
    view.queryByText("Write a price in whole rand above R0, for example R550."),
  );
  assert.equal(isBlocked(saveButton(view)), false);
});

test("a price written with a decimal comma is read as it is written: R550,00 is R550, and a guess is refused", async () => {
  const saves = [];
  const view = screen({ onSave: (patch) => saves.push(patch) });
  type(price1(view), "R550,00");
  await click(view.getByText("Save changes"));
  assert.deepEqual(saves[0], { "plans.plan1.price_cents": 55000 });
  type(price1(view), "R5,5,0");
  assert.equal(price1(view).getAttribute("aria-invalid"), "true");
  assert.ok(isBlocked(saveButton(view)));
  type(price1(view), "R2,50");
  assert.equal(
    price1(view).getAttribute("aria-invalid"),
    "true",
    "R2.50 is not whole rand",
  );
});

test("the buy-out price and the setup fee are checked and sent in cents", async () => {
  const saves = [];
  const view = screen({ onSave: (patch) => saves.push(patch) });
  const buyout = view.getByLabelText(
    "Price to buy the website when cancelling, in rand",
  );
  const setup = view.getByLabelText("Setup fee, in rand");
  type(setup, "R250");
  type(buyout, "R6,000");
  await click(view.getByText("Save changes"));
  assert.deepEqual(saves[0], {
    "plans.buyout_cents": 600000,
    "plans.setup_fee_cents": 25000,
  });
  type(setup, "free");
  assert.ok(view.getByText("Write the fee in whole rand, for example R0."));
  assert.ok(isBlocked(saveButton(view)));
  type(setup, "R0");
  assert.equal(isBlocked(saveButton(view)), false);
});

test("a plan's name, switch and feature lines, and who a new price reaches, each send their own key", async () => {
  const saves = [];
  const view = screen({ onSave: (patch) => saves.push(patch) });
  type(view.getByDisplayValue("Website and 3 posts a week"), "Starter");
  rtl.fireEvent.click(view.getByRole("switch", { name: "Starter on or off" }));
  const rebrand = view.getAllByRole("switch", {
    name: "New logo and brand look",
  });
  rtl.fireEvent.click(rebrand[0]);
  rtl.fireEvent.click(
    view.getByRole("button", { name: "Everyone, from their next payment" }),
  );
  assert.equal(
    view
      .getByRole("button", { name: "Everyone, from their next payment" })
      .getAttribute("aria-pressed"),
    "true",
  );
  assert.equal(
    view
      .getByRole("button", { name: "New clients only" })
      .getAttribute("aria-pressed"),
    "false",
  );
  await click(view.getByText("Save changes"));
  assert.deepEqual(saves[0], {
    "plans.plan1.name": "Starter",
    "plans.plan1.on": false,
    "plans.plan1.features.rebrand": true,
    "plans.price_applies_to": "everyone",
  });
});

test("an empty plan name shows an error and blocks Save", () => {
  const view = screen();
  type(view.getByDisplayValue("Website and 3 posts a week"), "  ");
  assert.ok(view.getByText("Give the plan a name."));
  assert.ok(isBlocked(saveButton(view)));
});

test("the board state shows the bar on first paint, and Save with nothing changed sends nothing", async () => {
  const saves = [];
  const view = screen({ onSave: (patch) => saves.push(patch) }, fixture);
  assert.ok(view.getByText(BAR));
  await click(view.getByText("Save changes"));
  assert.deepEqual(saves, []);
  absent(view.queryByText(BAR));
});

test("Save is a promise: the bar stays while it is pending, a double click sends once", async () => {
  const saves = [];
  let release;
  const view = screen({
    onSave: (patch) => {
      saves.push(patch);
      return new Promise((resolve) => {
        release = resolve;
      });
    },
  });
  type(price1(view), "R550");
  await click(view.getByText("Save changes"));
  await click(view.getByText("Save changes"));
  assert.equal(saves.length, 1);
  assert.ok(view.getByText(BAR), "the bar stays while it saves");
  await rtl.act(async () => {
    release();
  });
  absent(view.queryByText(BAR));
});

test("a refusal with a message per field shows it under the field and keeps the edit", async () => {
  const view = screen({
    onSave: async () => {
      throw new SettingsSaveError({
        "plans.plan1.price_cents": "Plan 1 cannot cost more than plan 2.",
      });
    },
  });
  type(price1(view), "R1,600");
  const log = console.error;
  console.error = () => {};
  try {
    await click(view.getByText("Save changes"));
  } finally {
    console.error = log;
  }
  assert.ok(view.getByText("Plan 1 cannot cost more than plan 2."));
  assert.equal(price1(view).value, "R1,600");
  assert.ok(view.getByText(BAR));
  type(price1(view), "R1,400");
  absent(view.queryByText("Plan 1 cannot cost more than plan 2."));
});

test("a 403 shows the error banner, not the generic line, and an edit takes it away", async () => {
  const view = screen({
    onSave: async () => {
      throw Object.assign(new Error("forbidden"), { status: 403 });
    },
  });
  type(price1(view), "R550");
  const log = console.error;
  console.error = () => {};
  try {
    await click(view.getByText("Save changes"));
  } finally {
    console.error = log;
  }
  assert.ok(view.getByText("Your role cannot change prices."));
  assert.ok(view.getByRole("alert"), "the banner is an alert");
  absent(view.queryByText("Your changes were not saved. Try again."));
  assert.ok(view.getByText(BAR), "the edit and the bar stay");
  type(price1(view), "R560");
  absent(view.queryByText("Your role cannot change prices."));
});

test("any other failure says so in the bar", async () => {
  const view = screen({
    onSave: async () => {
      throw new Error("network");
    },
  });
  type(price1(view), "R550");
  const log = console.error;
  console.error = () => {};
  try {
    await click(view.getByText("Save changes"));
  } finally {
    console.error = log;
  }
  assert.ok(view.getByText("Your changes were not saved. Try again."));
  absent(view.queryByText("Your role cannot change prices."));
});

test("draft follows the saved settings: live client counts keep an edit, new saved prices replace it", () => {
  const view = screen();
  type(price1(view), "R550");
  const live = structuredClone(calm);
  live.plans[0].clients = 39;
  live.needsCount = 7;
  view.rerender(React.createElement(SettingsPlansScreen, { vm: live }));
  assert.equal(price1(view).value, "R550");
  assert.ok(view.getByText(BAR));
  assert.ok(view.getByText("39 clients on this plan"));
  const saved = structuredClone(live);
  saved.plans[0].priceCents = 60000;
  view.rerender(React.createElement(SettingsPlansScreen, { vm: saved }));
  assert.equal(price1(view).value, "R600");
  absent(view.queryByText(BAR));
});

test("a plan with one client says so, and no copy carries an em-dash", () => {
  const one = structuredClone(calm);
  one.plans[1].clients = 1;
  const view = screen({}, one);
  assert.ok(view.getByText("1 client on this plan"));
  assert.ok(!view.container.textContent.includes(String.fromCharCode(0x2014)));
});
