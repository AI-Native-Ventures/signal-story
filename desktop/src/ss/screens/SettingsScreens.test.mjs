// P2-T11: the behaviour the brief pins for the two Settings screens (sending numbers, messages). The boards themselves
// are checked pixel for pixel by `pnpm -C desktop test:screens --grep "SettingsNumbers|SettingsMsgs"`; this file drives
// the screens in a DOM: unsaved_bar, window_and_gap_inputs, stop_word_chips, templates_table.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixtureOf = (name) =>
  JSON.parse(
    readFileSync(
      path.resolve(here, `../../../../ui-refs/fixtures/admin/${name}.json`),
      "utf8",
    ),
  );
const numbersFixture = fixtureOf("SettingsNumbers");
const messagesFixture = fixtureOf("SettingsMsgs");

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

let rtl;
let React;
let SettingsNumbersScreen;
let SettingsMessagesScreen;

before(async () => {
  Object.assign(globalThis, {
    document: dom.window.document,
    HTMLElement: dom.window.HTMLElement,
    IS_REACT_ACT_ENVIRONMENT: true,
    window: dom.window,
  });
  rtl = await import("@testing-library/react");
  React = await import("react");
  ({ SettingsNumbersScreen } = await import("./SettingsNumbers.tsx"));
  ({ SettingsMessagesScreen } = await import("./SettingsMessages.tsx"));
});

afterEach(() => rtl.cleanup());
after(() => dom.window.close());

const numbers = (props = {}) =>
  rtl.render(
    React.createElement(SettingsNumbersScreen, {
      vm: { ...numbersFixture, unsaved: false },
      ...props,
    }),
  );
const messages = (props = {}) =>
  rtl.render(
    React.createElement(SettingsMessagesScreen, {
      vm: { ...messagesFixture, unsaved: false, stopWordsEditable: true },
      ...props,
    }),
  );

const BAR = "You have changes that are not saved.";
const type = (el, value) => rtl.fireEvent.change(el, { target: { value } });
const isBlocked = (el) => el.getAttribute("aria-disabled") === "true";

test("unsaved_bar: appears on the first edit, Undo restores every field, Save emits one patch", () => {
  const changes = [];
  const saves = [];
  let undos = 0;
  const view = numbers({
    onChange: (patch) => changes.push(patch),
    onSave: (patch) => saves.push(patch),
    onUndo: () => undos++,
  });
  assert.equal(view.queryByText(BAR), null, "no bar before an edit");

  const start = view.getByLabelText("Send between, start time");
  type(start, "09:00");
  assert.ok(view.getByText(BAR), "the bar appears on the first edit");
  assert.deepEqual(changes, [{ windowStart: "09:00" }]);

  type(view.getByLabelText("New chats a day for Number 2"), "20");
  rtl.fireEvent.click(
    view.getByRole("switch", { name: "Slow down if Meta quality drops" }),
  );

  rtl.fireEvent.click(view.getByText("Undo"));
  assert.equal(undos, 1);
  assert.equal(view.queryByText(BAR), null, "Undo hides the bar");
  assert.equal(start.value, "08:00");
  assert.equal(view.getByLabelText("New chats a day for Number 2").value, "30");
  assert.equal(
    view
      .getByRole("switch", { name: "Slow down if Meta quality drops" })
      .getAttribute("aria-checked"),
    "true",
  );

  type(start, "09:00");
  type(view.getByLabelText("New chats a day for Number 2"), "20");
  rtl.fireEvent.click(view.getByText("Save changes"));
  assert.equal(saves.length, 1, "Save emits one patch");
  assert.deepEqual(saves[0], {
    windowStart: "09:00",
    numbers: [{ id: "number-2", newChatsPerDay: 20 }],
  });
  assert.equal(view.queryByText(BAR), null, "Save hides the bar");
});

test("unsaved_bar: the board state (unsaved on first paint) shows the bar", () => {
  const view = rtl.render(
    React.createElement(SettingsNumbersScreen, { vm: numbersFixture }),
  );
  assert.ok(view.getByText(BAR));
});

test("window_and_gap_inputs: 08:00 to 18:00 and 3 to 6 minutes; bad ranges show an inline error and block Save", () => {
  const saves = [];
  const view = numbers({ onSave: (patch) => saves.push(patch) });
  const start = view.getByLabelText("Send between, start time");
  const gap = view.getByLabelText("One message every, minutes");
  assert.equal(start.value, "08:00");
  assert.ok(view.getByText("and 18:00"));
  assert.equal(gap.value, "3 to 6");
  assert.ok(view.getByText("minutes"));

  // Start must be before the end of the window.
  type(start, "18:00");
  assert.ok(view.getByText("Start must be before 18:00."));
  assert.ok(isBlocked(view.getByText("Save changes").closest("button, a")));
  rtl.fireEvent.click(view.getByText("Save changes"));
  assert.equal(saves.length, 0, "an invalid window is not saved");
  type(start, "07:30");
  assert.equal(view.queryByText("Start must be before 18:00."), null);

  // The shortest gap cannot be longer than the longest.
  type(gap, "7 to 6");
  assert.ok(
    view.getByText("The first number must not be more than the second."),
  );
  type(gap, "soon");
  assert.ok(view.getByText("Write two numbers, for example 3 to 6."));
  type(gap, "4 to 8");
  assert.equal(
    view.queryByText("Write two numbers, for example 3 to 6."),
    null,
  );

  rtl.fireEvent.click(view.getByText("Save changes"));
  assert.equal(saves.length, 1);
  assert.deepEqual(saves[0], {
    windowStart: "07:30",
    gapMinutes: { min: 4, max: 8 },
  });
});

test("approve_each_list: the switch is on and cannot be switched off", () => {
  const changes = [];
  const view = numbers({ onChange: (patch) => changes.push(patch) });
  const sw = view.getByRole("switch", { name: "You approve each day's list" });
  assert.equal(sw.getAttribute("aria-checked"), "true");
  rtl.fireEvent.click(sw);
  assert.equal(sw.getAttribute("aria-checked"), "true");
  assert.deepEqual(changes, []);
  assert.equal(view.queryByText(BAR), null);
});

test("stop_word_chips: five chips; adding Hamba adds a chip; adding no is refused inline", () => {
  const added = [];
  const view = messages({ onAddStopWord: (word) => added.push(word) });
  const chips = () =>
    [
      ...view.getByRole("list", { name: "Words that stop all messages" })
        .children,
    ].map((li) => li.textContent);
  assert.deepEqual(chips(), [
    "Stop",
    "Unsubscribe",
    "Remove me",
    "Yeka",
    "Emisa",
  ]);

  const field = view.getByLabelText("Add a word");
  type(field, "Hamba");
  rtl.fireEvent.click(view.getByText("Add word"));
  assert.deepEqual(chips(), [
    "Stop",
    "Unsubscribe",
    "Remove me",
    "Yeka",
    "Emisa",
    "Hamba",
  ]);
  assert.deepEqual(added, ["Hamba"]);
  assert.ok(view.getByText(BAR), "adding a word is an unsaved change");

  type(view.getByLabelText("Add a word"), "no");
  rtl.fireEvent.click(view.getByText("Add word"));
  assert.ok(view.getByText("Use at least 4 characters."));
  assert.equal(chips().includes("no"), false);
  assert.deepEqual(added, ["Hamba"], "a refused word is not reported");

  type(view.getByLabelText("Add a word"), "stop");
  rtl.fireEvent.click(view.getByText("Add word"));
  assert.ok(view.getByText("That word is already on the list."));
});

test("stop_word_chips: the board draws no add field", () => {
  const view = rtl.render(
    React.createElement(SettingsMessagesScreen, { vm: messagesFixture }),
  );
  assert.equal(view.queryByLabelText("Add a word"), null);
});

test("templates_table: seven rows in board order, First offer Marketing Approved, Receipt Utility In review", () => {
  const view = messages();
  const table = view.getByRole("table", { name: "WhatsApp templates" });
  const rows = [...table.querySelectorAll("tbody tr")].map((tr) =>
    [...tr.children].map((cell) => cell.textContent.trim()).join(" "),
  );
  assert.deepEqual(rows, [
    "First offer Marketing Approved Edit",
    "Your preview is ready Utility Approved Edit",
    "You have a new message Utility Approved Edit",
    "Your posts are ready Utility Approved Edit",
    "Payment failed Utility Approved Edit",
    "Receipt Utility In review Edit",
    "Sign in code Sign in code Approved Edit",
  ]);
});

test("draft follows the view model: a new model replaces the edit, an equal one keeps it", () => {
  const vm = { ...numbersFixture, unsaved: false };
  const view = rtl.render(React.createElement(SettingsNumbersScreen, { vm }));
  const start = () => view.getByLabelText("Send between, start time");
  type(start(), "09:00");
  assert.ok(view.getByText(BAR));

  // A parent that rebuilds an equal model keeps the edit in progress.
  view.rerender(
    React.createElement(SettingsNumbersScreen, { vm: structuredClone(vm) }),
  );
  assert.equal(start().value, "09:00");
  assert.ok(view.getByText(BAR));

  // New numbers from the server replace the draft and the bar.
  view.rerender(
    React.createElement(SettingsNumbersScreen, {
      vm: {
        ...vm,
        windowStart: "10:00",
        numbers: vm.numbers.slice(0, 1),
      },
    }),
  );
  assert.equal(start().value, "10:00");
  assert.equal(view.queryByText(BAR), null);
  assert.equal(view.queryByLabelText("New chats a day for Number 2"), null);
  assert.ok(view.getByLabelText("New chats a day for Number 1"));
});

test("number rows: editing and switching one number reports that number only", () => {
  const changes = [];
  const saves = [];
  const view = numbers({
    onChange: (patch) => changes.push(patch),
    onSave: (patch) => saves.push(patch),
  });
  type(view.getByLabelText("New chats a day for Number 1"), "25");
  rtl.fireEvent.click(view.getByRole("switch", { name: "Number 2 on or off" }));
  assert.deepEqual(changes, [
    { numbers: [{ id: "number-1", newChatsPerDay: 25 }] },
    { numbers: [{ id: "number-2", on: false }] },
  ]);
  type(view.getByLabelText("New chats a day for Number 1"), "lots");
  assert.ok(view.getByText("Use a whole number from 0 to 999."));
  assert.equal(
    changes.length,
    2,
    `an invalid value is not reported ${JSON.stringify(changes)}`,
  );
  type(view.getByLabelText("New chats a day for Number 1"), "25");
  rtl.fireEvent.click(view.getByText("Save changes"));
  assert.deepEqual(saves, [
    {
      numbers: [
        { id: "number-1", newChatsPerDay: 25 },
        { id: "number-2", on: false },
      ],
    },
  ]);
});

test("messages: switches, pills and fields report their edit; Undo restores them; Save emits one patch", () => {
  const changes = [];
  const saves = [];
  const view = messages({
    onChange: (patch) => changes.push(patch),
    onSave: (patch) => saves.push(patch),
  });
  assert.equal(view.queryByText(BAR), null);
  rtl.fireEvent.click(view.getByRole("switch", { name: /^French/ }));
  rtl.fireEvent.click(view.getByText("The original only"));
  type(view.getByLabelText("Most notices to one person a day, number"), "3");
  type(view.getByLabelText("No notices between, start time"), "19:00");
  rtl.fireEvent.click(
    view.getByRole("switch", {
      name: "After the first yes, chat stays in the app",
    }),
  );
  assert.ok(view.getByText(BAR));
  assert.deepEqual(changes, [
    { french: false },
    { readChatsIn: "originalOnly" },
    { maxNoticesPerDay: 3 },
    { quietStart: "19:00" },
    { chatStaysInApp: false },
  ]);

  rtl.fireEvent.click(view.getByText("Undo"));
  assert.equal(view.queryByText(BAR), null);
  assert.equal(
    view.getByRole("switch", { name: /^French/ }).getAttribute("aria-checked"),
    "true",
  );
  assert.equal(
    view.getByText("English, with the original").getAttribute("aria-pressed") ??
      view
        .getByText("English, with the original")
        .closest("button")
        .getAttribute("aria-pressed"),
    "true",
  );
  assert.equal(
    view.getByLabelText("Most notices to one person a day, number").value,
    "2",
  );

  rtl.fireEvent.click(view.getByRole("switch", { name: /^French/ }));
  type(view.getByLabelText("No notices between, start time"), "19:00");
  rtl.fireEvent.click(view.getByText("Save changes"));
  assert.deepEqual(saves, [{ french: false, quietStart: "19:00" }]);
});

test("messages: a bad time or count shows an inline error and blocks Save", () => {
  const saves = [];
  const view = messages({ onSave: (patch) => saves.push(patch) });
  type(view.getByLabelText("No notices between, start time"), "25:00");
  assert.ok(
    view.getByText("Write the time as hours and minutes, for example 18:00."),
  );
  type(view.getByLabelText("Most notices to one person a day, number"), "x");
  assert.ok(view.getByText("Use a whole number from 0 to 99."));
  rtl.fireEvent.click(view.getByText("Save changes"));
  assert.equal(saves.length, 0);
});

test("stop words: the saved list goes out whole on Save; a word is trimmed and checked for letters and length", () => {
  const saves = [];
  const added = [];
  const view = messages({
    onSave: (patch) => saves.push(patch),
    onAddStopWord: (w) => added.push(w),
  });
  type(view.getByLabelText("Add a word"), "  Hamba  kahle ");
  assert.equal(
    view.queryByText(BAR),
    null,
    "typing a word is not a saved change",
  );
  rtl.fireEvent.click(view.getByText("Add word"));
  assert.deepEqual(added, ["Hamba kahle"]);
  type(view.getByLabelText("Add a word"), "stop it 2");
  rtl.fireEvent.click(view.getByText("Add word"));
  assert.ok(view.getByText("Use letters and spaces only."));
  type(view.getByLabelText("Add a word"), "a".repeat(41));
  rtl.fireEvent.click(view.getByText("Add word"));
  assert.ok(view.getByText("Use at most 40 characters."));
  rtl.fireEvent.click(view.getByText("Save changes"));
  assert.deepEqual(saves, [
    {
      stopWords: [
        "Stop",
        "Unsubscribe",
        "Remove me",
        "Yeka",
        "Emisa",
        "Hamba kahle",
      ],
    },
  ]);
});

test("no em-dash in what either screen shows", () => {
  const a = numbers({ vm: numbersFixture });
  assert.equal(a.container.textContent.includes("\u2014"), false);
  rtl.cleanup();
  const b = messages();
  assert.equal(b.container.textContent.includes("\u2014"), false);
});
