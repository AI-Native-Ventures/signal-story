// P4-T17: Settings, Add-ons. The look is checked by the board pixel check (pnpm -C desktop test:screens --grep
// admin/SettingsAddons); this is what the screen promises and what a person does with it: the six rows, Ads off with its
// price shut, one patch per Save that becomes one write per changed key, Undo, and the server's refusal.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixture = JSON.parse(
  readFileSync(
    path.resolve(
      here,
      "../../../../ui-refs/fixtures/admin/SettingsAddons.json",
    ),
    "utf8",
  ),
);
const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

let rtl;
let React;
let SettingsAddonsScreen;
let SettingsSaveError;
let vm;

before(async () => {
  Object.assign(globalThis, {
    document: dom.window.document,
    HTMLElement: dom.window.HTMLElement,
    IS_REACT_ACT_ENVIRONMENT: true,
    window: dom.window,
  });
  rtl = await import("@testing-library/react");
  React = await import("react");
  ({ SettingsAddonsScreen } = await import("./SettingsAddons.tsx"));
  ({ SettingsSaveError } = await import("./settingsSave.ts"));
  vm = await import("./SettingsAddons.vm.ts");
});
afterEach(() => rtl.cleanup());
after(() => dom.window.close());

const BAR = "You have changes that are not saved.";
const FAILED = "Your changes were not saved. Try again.";
const quiet = () => ({ ...structuredClone(fixture), unsaved: false });
const show = (props = {}) =>
  rtl.render(
    React.createElement(SettingsAddonsScreen, { vm: quiet(), ...props }),
  );
const type = (el, value) => rtl.fireEvent.change(el, { target: { value } });
const click = (el) =>
  rtl.act(async () => {
    rtl.fireEvent.click(el);
  });
const price = (view, name) => view.getByLabelText(`Price of ${name}`);
const toggle = (view, name) =>
  view.getByRole("switch", {
    name: /^(First charge|Full price)/.test(name) ? name : `${name} on or off`,
  });
const absent = (found, message) =>
  assert.ok(found === null, message ?? "expected no element");

test("add_on_rows: the six add-ons in board order, each with its words and price", () => {
  const view = show();
  const names = [
    "We post for you",
    "Google care",
    "WhatsApp assistant",
    "Menu and WhatsApp orders",
    "A person for support",
    "Ads run for you",
  ];
  const prices = ["R500", "R300", "R500", "R500", "R500", "R750"];
  const notes = [
    "We put every post up",
    "Reviews asked for and answered",
    "Answers their customers day and night",
    "Shown to food businesses only",
    "The entrepreneur earns R200 of it",
    "Plus the ad budget. Not on sale yet.",
  ];
  names.forEach((name, i) => {
    assert.equal(price(view, name).value, prices[i], name);
    assert.ok(view.getByText(notes[i]), notes[i]);
    assert.ok(toggle(view, name), `${name} switch`);
  });
  const order = view
    .getAllByLabelText(/^Price of /)
    .map((el) => el.getAttribute("aria-label").replace("Price of ", ""));
  assert.deepEqual(order, names);
  assert.equal(view.getAllByText("a month").length, 6);
});

test("ads_row_is_off_and_its_price_disabled: turning it on opens the price, turning it off shuts it", () => {
  const view = show();
  const ads = toggle(view, "Ads run for you");
  assert.equal(ads.getAttribute("aria-checked"), "false");
  assert.equal(price(view, "Ads run for you").disabled, true);
  for (const name of ["We post for you", "A person for support"]) {
    assert.equal(toggle(view, name).getAttribute("aria-checked"), "true");
    assert.equal(price(view, name).disabled, false);
  }
  rtl.fireEvent.click(ads);
  assert.equal(price(view, "Ads run for you").disabled, false);
  rtl.fireEvent.click(toggle(view, "We post for you"));
  assert.equal(price(view, "We post for you").disabled, true);
});

test("the person's note follows the view model: R200 here, R250 when the model says so", () => {
  const next = quiet();
  next.entrepreneurEarnsCents = 25000;
  const view = rtl.render(
    React.createElement(SettingsAddonsScreen, { vm: next }),
  );
  assert.ok(view.getByText("The entrepreneur earns R250 of it"));
});

test("mid_month_card: its title and two switches, both on", () => {
  const view = show();
  assert.ok(
    view.getByRole("heading", { name: "Adding one in the middle of a month" }),
  );
  for (const name of [
    "First charge covers only the days left to the 25th",
    "Full price from the next 25th",
  ])
    assert.equal(toggle(view, name).getAttribute("aria-checked"), "true", name);
});

test("the mid-month words name the billing day from the view model, with its ordinal", () => {
  const cases = [
    [1, "1st"],
    [2, "2nd"],
    [3, "3rd"],
    [4, "4th"],
    [11, "11th"],
    [12, "12th"],
    [13, "13th"],
    [21, "21st"],
    [22, "22nd"],
    [23, "23rd"],
    [25, "25th"],
    [28, "28th"],
  ];
  for (const [day, word] of cases) {
    const next = quiet();
    next.cycleDay = day;
    const view = rtl.render(
      React.createElement(SettingsAddonsScreen, { vm: next }),
    );
    assert.ok(
      view.getByText(`First charge covers only the days left to the ${word}`),
      word,
    );
    assert.ok(view.getByText(`Full price from the next ${word}`), word);
    view.unmount();
  }
});

test("a billing day changed elsewhere moves the words on a screen already open", () => {
  const view = show();
  assert.ok(view.getByText("Full price from the next 25th"));
  const next = quiet();
  next.cycleDay = 22;
  view.rerender(React.createElement(SettingsAddonsScreen, { vm: next }));
  assert.ok(view.getByText("Full price from the next 22nd"));
  absent(view.queryByText("Full price from the next 25th"));
});

test("save_sends_one_PUT_per_changed_key: 550 on We post for you is one write of 55_000, and the bar shows only after a change", async () => {
  const saves = [];
  const view = show({ onSave: (patch) => saves.push(patch) });
  absent(view.queryByText(BAR), "no bar before a change");
  type(price(view, "We post for you"), "550");
  assert.ok(view.getByText(BAR), "the bar appears on the change");
  await click(view.getByText("Save changes"));
  assert.equal(saves.length, 1, "one Save, one patch");
  assert.deepEqual(saves[0], {
    addOns: [{ id: "posting", priceCents: 55_000 }],
  });
  assert.deepEqual(vm.addonsWrites(saves[0]), [
    { key: "addons.posting.price_cents", value: 55_000 },
  ]);
  absent(view.queryByText(BAR), "Save hides the bar");
});

test("several changes are several writes, one per key, in board order", async () => {
  const saves = [];
  const view = show({ onSave: (patch) => saves.push(patch) });
  type(price(view, "Google care"), "R350.50");
  type(price(view, "We post for you"), "R1,250");
  rtl.fireEvent.click(toggle(view, "Ads run for you"));
  rtl.fireEvent.click(toggle(view, "Full price from the next 25th"));
  await click(view.getByText("Save changes"));
  assert.deepEqual(saves[0], {
    addOns: [
      { id: "posting", priceCents: 125_000 },
      { id: "google_care", priceCents: 35_050 },
      { id: "ads", on: true },
    ],
    midMonth: { fullPriceFromNextCycle: false },
  });
  assert.deepEqual(vm.addonsWrites(saves[0]), [
    { key: "addons.posting.price_cents", value: 125_000 },
    { key: "addons.google_care_cents", value: 35_050 },
    { key: "addons.ads_enabled", value: true },
    { key: "addons.full_price_next_cycle", value: false },
  ]);
});

test("Undo puts every price and switch back and hides the bar", () => {
  let undos = 0;
  const view = show({ onUndo: () => undos++ });
  type(price(view, "We post for you"), "550");
  rtl.fireEvent.click(toggle(view, "Ads run for you"));
  rtl.fireEvent.click(toggle(view, "Full price from the next 25th"));
  rtl.fireEvent.click(view.getByText("Undo"));
  assert.equal(undos, 1);
  absent(view.queryByText(BAR));
  assert.equal(price(view, "We post for you").value, "R500");
  assert.equal(
    toggle(view, "Ads run for you").getAttribute("aria-checked"),
    "false",
  );
  assert.equal(
    toggle(view, "Full price from the next 25th").getAttribute("aria-checked"),
    "true",
  );
});

test("the board draws the bar before any edit; Save with nothing changed writes nothing", async () => {
  const saves = [];
  const view = rtl.render(
    React.createElement(SettingsAddonsScreen, {
      vm: structuredClone(fixture),
      onSave: (patch) => saves.push(patch),
    }),
  );
  assert.ok(view.getByText(BAR));
  await click(view.getByText("Save changes"));
  assert.deepEqual(saves, []);
  absent(view.queryByText(BAR));
});

test("the same amount typed another way is not a change", async () => {
  const saves = [];
  const view = show({ onSave: (patch) => saves.push(patch) });
  type(price(view, "We post for you"), "500");
  await click(view.getByText("Save changes"));
  assert.deepEqual(saves, []);
});

test("a price that is not an amount shows its words and blocks Save", async () => {
  const saves = [];
  const view = show({ onSave: (patch) => saves.push(patch) });
  const field = price(view, "Google care");
  type(field, "lots");
  assert.ok(view.getByText("Use rand, like R500"));
  assert.equal(field.getAttribute("aria-invalid"), "true");
  assert.equal(
    view
      .getByText("Save changes")
      .closest("button, a")
      .getAttribute("aria-disabled"),
    "true",
  );
  await click(view.getByText("Save changes"));
  assert.deepEqual(saves, []);
  type(field, "R300");
  absent(view.queryByText("Use rand, like R500"));
});

test("a refused Save keeps every edit and the bar, and shows the server's words under the price", async () => {
  const view = show({
    onSave: async () => {
      throw new SettingsSaveError({
        "addons.posting.price_cents": "Price must be under R10,000",
      });
    },
  });
  type(price(view, "We post for you"), "20000");
  await click(view.getByText("Save changes"));
  assert.ok(view.getByText("Price must be under R10,000"));
  assert.ok(view.getByText(BAR));
  assert.equal(price(view, "We post for you").value, "20000");
  type(price(view, "We post for you"), "900");
  absent(view.queryByText("Price must be under R10,000"));
});

test("a refusal with no field to sit under says so in the bar", async () => {
  const view = show({
    onSave: async () => {
      throw new Error("offline");
    },
  });
  type(price(view, "We post for you"), "550");
  await click(view.getByText("Save changes"));
  assert.ok(view.getByText(FAILED));
  assert.ok(view.getByText(BAR));
});

test("parsePriceCents reads rand and cents apart and refuses anything else", () => {
  assert.equal(vm.parsePriceCents("550"), 55_000);
  assert.equal(vm.parsePriceCents(" R550 "), 55_000);
  assert.equal(vm.parsePriceCents("R1,250"), 125_000);
  assert.equal(vm.parsePriceCents("R550.5"), 55_050);
  assert.equal(vm.parsePriceCents("R550.05"), 55_005);
  assert.equal(vm.parsePriceCents("0"), 0);
  for (const bad of ["", "R", "-5", "5.555", "1,25", "R 5 0", "abc", "1e3"])
    assert.equal(vm.parsePriceCents(bad), undefined, bad);
});
