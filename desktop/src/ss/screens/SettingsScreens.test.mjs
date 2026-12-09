// P2-T11: the behaviour the brief pins for the two Settings screens (sending numbers, messages). The boards themselves
// are checked pixel for pixel by `pnpm -C desktop test:screens --grep "SettingsNumbers|SettingsMsgs"`; this file drives
// the screens in a DOM: unsaved_bar, window_and_gap_inputs, stop_word_chips, templates_table, and the save contract
// (the draft follows the saved settings only, Save is a promise, the server's field errors show inline).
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
  ({ SettingsNumbersScreen } = await import("./SettingsNumbers.tsx"));
  ({ SettingsMessagesScreen } = await import("./SettingsMessages.tsx"));
  ({ SettingsSaveError } = await import("./settingsSave.ts"));
});

afterEach(() => rtl.cleanup());
after(() => dom.window.close());

const numbersVm = { ...numbersFixture, unsaved: false };
const messagesVm = {
  ...messagesFixture,
  unsaved: false,
  stopWordsEditable: true,
};
const numbers = (props = {}) =>
  rtl.render(
    React.createElement(SettingsNumbersScreen, { vm: numbersVm, ...props }),
  );
const messages = (props = {}) =>
  rtl.render(
    React.createElement(SettingsMessagesScreen, { vm: messagesVm, ...props }),
  );

// Built from its code point: the check must not put the character in the source.
const EM_DASH = String.fromCharCode(0x2014);
const BAR = "You have changes that are not saved.";
const FAILED = "Your changes were not saved. Try again.";
const type = (el, value) => rtl.fireEvent.change(el, { target: { value } });
/** A click inside act, so the promises a Save starts have settled when it returns. */
const click = (el) =>
  rtl.act(async () => {
    rtl.fireEvent.click(el);
  });
const isBlocked = (el) => el.getAttribute("aria-disabled") === "true";
const deferred = () => {
  let resolve;
  let reject;
  const promise = new Promise((a, b) => {
    resolve = a;
    reject = b;
  });
  return { promise, resolve, reject };
};
/** An element query that found nothing. (assert.equal on a DOM element would print the whole tree on failure.) */
const absent = (found, message) =>
  assert.ok(found === null, message ?? "expected no element");
const APPROVE = /^You approve each day's list/;

test("unsaved_bar: appears on the first edit, Undo restores every field, Save emits one patch", async () => {
  const changes = [];
  const saves = [];
  let undos = 0;
  const view = numbers({
    onChange: (patch) => changes.push(patch),
    onSave: async (patch) => {
      saves.push(patch);
    },
    onUndo: () => undos++,
  });
  absent(view.queryByText(BAR), "no bar before an edit");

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
  absent(view.queryByText(BAR), "Undo hides the bar");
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
  await click(view.getByText("Save changes"));
  assert.equal(saves.length, 1, "Save emits one patch");
  assert.deepEqual(saves[0], {
    windowStart: "09:00",
    numbers: [{ id: "number-2", newChatsPerDay: 20 }],
  });
  absent(view.queryByText(BAR), "Save hides the bar");
});

test("unsaved_bar: the board state (unsaved on first paint) shows the bar, and Save with nothing changed sends nothing", async () => {
  const saves = [];
  const view = rtl.render(
    React.createElement(SettingsNumbersScreen, {
      vm: numbersFixture,
      onSave: (patch) => saves.push(patch),
    }),
  );
  assert.ok(view.getByText(BAR));
  await click(view.getByText("Save changes"));
  assert.deepEqual(saves, []);
  absent(view.queryByText(BAR));
});

test("unsaved_bar: an edit that is typed back to the saved value hides the bar", () => {
  const view = numbers();
  const start = view.getByLabelText("Send between, start time");
  type(start, "09:00");
  assert.ok(view.getByText(BAR));
  type(start, "08:00");
  absent(view.queryByText(BAR));
  const switchName = { name: "Slow down if Meta quality drops" };
  rtl.fireEvent.click(view.getByRole("switch", switchName));
  assert.ok(view.getByText(BAR));
  rtl.fireEvent.click(view.getByRole("switch", switchName));
  absent(view.queryByText(BAR));
});

test("window_and_gap_inputs: 08:00 to 18:00 and 3 to 6 minutes; bad values show an inline error and block Save", async () => {
  const saves = [];
  const view = numbers({ onSave: (patch) => saves.push(patch) });
  const start = view.getByLabelText("Send between, start time");
  const gap = view.getByLabelText("One message every, minutes");
  assert.equal(start.value, "08:00");
  assert.ok(view.getByText("and 18:00"));
  assert.equal(gap.value, "3 to 6");
  assert.ok(view.getByText("minutes"));

  // The window may only narrow: not before 08:00, and start must be before the end.
  type(start, "18:00");
  assert.ok(view.getByText("Start must be before 18:00."));
  assert.ok(isBlocked(view.getByText("Save changes").closest("button, a")));
  await click(view.getByText("Save changes"));
  assert.equal(saves.length, 0, "an invalid window is not saved");
  type(start, "07:30");
  assert.ok(view.getByText("Start cannot be before 08:00."));
  type(start, "tomorrow");
  assert.ok(
    view.getByText("Write the time as hours and minutes, for example 08:00."),
  );
  type(start, "09:00");
  absent(view.queryByText("Start cannot be before 08:00."));

  // The shortest gap cannot be longer than the longest, and a gap is 1 to 60 minutes (20 to 3600 seconds).
  type(gap, "7 to 6");
  assert.ok(
    view.getByText("The first number must not be more than the second."),
  );
  type(gap, "0 to 0");
  assert.ok(view.getByText("Use whole minutes from 1 to 60."));
  type(gap, "3 to 61");
  assert.ok(view.getByText("Use whole minutes from 1 to 60."));
  type(gap, "soon");
  assert.ok(view.getByText("Write two numbers, for example 3 to 6."));
  type(gap, "4 to 8");
  absent(view.queryByText("Write two numbers, for example 3 to 6."));

  await click(view.getByText("Save changes"));
  assert.equal(saves.length, 1);
  assert.deepEqual(saves[0], {
    windowStart: "09:00",
    gapMinutes: { min: 4, max: 8 },
  });
});

test("approve_each_list: the switch is on and cannot be switched off, and says so to a screen reader", () => {
  const changes = [];
  const view = numbers({ onChange: (patch) => changes.push(patch) });
  const sw = view.getByRole("switch", { name: APPROVE });
  assert.equal(sw.getAttribute("aria-checked"), "true");
  assert.equal(
    sw.getAttribute("aria-labelledby").split(" ").length,
    2,
    "named by its label and a hint",
  );
  assert.ok(
    sw
      .getAttribute("aria-labelledby")
      .split(" ")
      .every((id) => {
        return view.container.querySelector(`[id="${id}"]`);
      }),
  );
  assert.equal(
    view.getByText("Always on for now.").hidden,
    true,
    "the hint is hidden text: read out with the name, not drawn",
  );
  rtl.fireEvent.click(sw);
  assert.equal(sw.getAttribute("aria-checked"), "true");
  assert.deepEqual(changes, []);
  absent(view.queryByText(BAR));
});

test("draft follows the saved settings: a new value replaces the edit, a live counter or an equal model keeps it", () => {
  const vm = numbersVm;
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

  // Live figures move while the page is open: a message goes out, the nav count changes. The edit stays.
  const live = structuredClone(vm);
  live.numbers[0].sentToday = 31;
  live.numbers[0].quality = "medium";
  live.needsCount = 6;
  view.rerender(React.createElement(SettingsNumbersScreen, { vm: live }));
  assert.equal(start().value, "09:00");
  assert.ok(view.getByText(BAR));
  assert.ok(view.getByText("31"), "the live figure is shown");
  assert.ok(view.getByText("Medium"));

  // New saved settings from the server replace the draft and the bar.
  view.rerender(
    React.createElement(SettingsNumbersScreen, {
      vm: { ...vm, windowStart: "10:00", numbers: vm.numbers.slice(0, 1) },
    }),
  );
  assert.equal(start().value, "10:00");
  absent(view.queryByText(BAR));
  absent(view.queryByLabelText("New chats a day for Number 2"));
  assert.ok(view.getByLabelText("New chats a day for Number 1"));
});

test("messages: live changes (the nav count, a template's review) keep an edit, new saved settings replace it", () => {
  const vm = messagesVm;
  const view = rtl.render(React.createElement(SettingsMessagesScreen, { vm }));
  type(view.getByLabelText("Most notices to one person a day, number"), "3");
  assert.ok(view.getByText(BAR));
  const live = structuredClone(vm);
  live.needsCount = 9;
  live.templates[5].meta = "approved";
  live.frenchApproved = 6;
  view.rerender(React.createElement(SettingsMessagesScreen, { vm: live }));
  assert.equal(
    view.getByLabelText("Most notices to one person a day, number").value,
    "3",
  );
  assert.ok(view.getByText(BAR));
  view.rerender(
    React.createElement(SettingsMessagesScreen, {
      vm: { ...live, maxNoticesPerDay: 4 },
    }),
  );
  assert.equal(
    view.getByLabelText("Most notices to one person a day, number").value,
    "4",
  );
  absent(view.queryByText(BAR));
});

test("number rows: editing and switching one number reports that number only", async () => {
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
  await click(view.getByText("Save changes"));
  assert.deepEqual(saves, [
    {
      numbers: [
        { id: "number-1", newChatsPerDay: 25 },
        { id: "number-2", on: false },
      ],
    },
  ]);
});

test("save_contract: the bar and the edits stay until the promise resolves, then become the saved copy", async () => {
  const pending = deferred();
  const saves = [];
  const view = numbers({
    onSave: (patch) => {
      saves.push(patch);
      return pending.promise;
    },
  });
  const start = view.getByLabelText("Send between, start time");
  type(start, "09:00");
  await click(view.getByText("Save changes"));
  assert.equal(saves.length, 1);
  assert.ok(view.getByText(BAR), "the bar stays while the server answers");
  assert.equal(start.value, "09:00");
  const save = view.getByText("Save changes").closest("button, a");
  assert.equal(save.getAttribute("aria-busy"), "true");
  await click(save);
  assert.equal(saves.length, 1, "a second click while saving sends nothing");

  await rtl.act(async () => {
    pending.resolve();
    await pending.promise;
  });
  absent(view.queryByText(BAR));
  assert.equal(start.value, "09:00");
  // The saved copy is now 09:00: Undo after a further edit goes back to it.
  type(start, "10:00");
  rtl.fireEvent.click(view.getByText("Undo"));
  assert.equal(start.value, "09:00");
});

test("save_contract: a refused Save keeps the draft and the bar and shows the server's field errors inline", async () => {
  let attempts = 0;
  const view = numbers({
    onSave: async () => {
      attempts++;
      if (attempts === 1)
        throw new SettingsSaveError({
          windowStart: "Start can only be 08:00 or later.",
          "numbers.number-2.newChatsPerDay": "That is more than Meta allows.",
        });
    },
  });
  const start = view.getByLabelText("Send between, start time");
  type(start, "09:00");
  type(view.getByLabelText("New chats a day for Number 2"), "900");
  await click(view.getByText("Save changes"));
  assert.ok(view.getByText(BAR), "the bar stays");
  assert.equal(start.value, "09:00", "the draft stays");
  assert.ok(view.getByText("Start can only be 08:00 or later."));
  assert.ok(view.getByText("That is more than Meta allows."));
  absent(view.queryByText(FAILED), "every message has a field");
  assert.equal(
    start.getAttribute("aria-invalid"),
    "true",
    "the field is marked invalid",
  );

  // Editing a field takes its server message away; the other stays until it is edited.
  type(start, "09:30");
  absent(view.queryByText("Start can only be 08:00 or later."));
  assert.ok(view.getByText("That is more than Meta allows."));

  // Saving again goes to the server again, and now it is accepted.
  await click(view.getByText("Save changes"));
  assert.equal(attempts, 2);
  absent(view.queryByText(BAR));
  absent(view.queryByText("That is more than Meta allows."));
});

test("save_contract: a refusal with no field to show it under says so in the bar; Undo clears it", async () => {
  const view = numbers({
    onSave: async () => {
      throw new Error("network down");
    },
  });
  type(view.getByLabelText("Send between, start time"), "09:00");
  await click(view.getByText("Save changes"));
  assert.ok(view.getByText(BAR));
  assert.ok(view.getByText(FAILED));
  rtl.fireEvent.click(view.getByText("Undo"));
  absent(view.queryByText(FAILED));

  // A server message for a setting this screen has no field for (a switch) is also said in the bar.
  rtl.cleanup();
  const other = numbers({
    onSave: async () => {
      throw new SettingsSaveError({ slowDownOnQualityDrop: "Not allowed." });
    },
  });
  rtl.fireEvent.click(
    other.getByRole("switch", { name: "Slow down if Meta quality drops" }),
  );
  await click(other.getByText("Save changes"));
  assert.ok(other.getByText(FAILED));
});

test("messages: a refused Save shows the server's message under the field and keeps the draft", async () => {
  const view = messages({
    onSave: async () => {
      throw new SettingsSaveError({
        quietStart: "Quiet hours must start later.",
      });
    },
  });
  type(view.getByLabelText("No notices between, start time"), "19:00");
  await click(view.getByText("Save changes"));
  assert.ok(view.getByText("Quiet hours must start later."));
  assert.ok(view.getByText(BAR));
  assert.equal(
    view.getByLabelText("No notices between, start time").value,
    "19:00",
  );
});

test("messages: switches, pills and fields report their edit; Undo restores them; Save emits one patch", async () => {
  const changes = [];
  const saves = [];
  const view = messages({
    onChange: (patch) => changes.push(patch),
    onSave: (patch) => saves.push(patch),
  });
  absent(view.queryByText(BAR));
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
  absent(view.queryByText(BAR));
  assert.equal(
    view.getByRole("switch", { name: /^French/ }).getAttribute("aria-checked"),
    "true",
  );
  assert.equal(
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
  await click(view.getByText("Save changes"));
  assert.deepEqual(saves, [{ french: false, quietStart: "19:00" }]);
});

test("messages: a bad time or count shows an inline error and blocks Save", async () => {
  const saves = [];
  const view = messages({ onSave: (patch) => saves.push(patch) });
  type(view.getByLabelText("No notices between, start time"), "25:00");
  assert.ok(
    view.getByText("Write the time as hours and minutes, for example 18:00."),
  );
  type(view.getByLabelText("Most notices to one person a day, number"), "x");
  assert.ok(view.getByText("Use a whole number from 0 to 99."));
  await click(view.getByText("Save changes"));
  assert.equal(saves.length, 0);
});

const chipsOf = (view) =>
  [
    ...view.getByRole("list", { name: "Words that stop all messages" })
      .children,
  ].map((li) => li.textContent);
const addWord = (view, word) => {
  type(view.getByLabelText("Add a word"), word);
  rtl.fireEvent.click(view.getByText("Add word"));
};

test("stop_word_chips: five chips; adding Hamba adds a chip; adding no is refused inline", () => {
  const view = messages();
  assert.deepEqual(chipsOf(view), [
    "Stop",
    "Unsubscribe",
    "Remove me",
    "Yeka",
    "Emisa",
  ]);
  addWord(view, "Hamba");
  assert.deepEqual(chipsOf(view), [
    "Stop",
    "Unsubscribe",
    "Remove me",
    "Yeka",
    "Emisa",
    "Hamba",
  ]);
  assert.ok(view.getByText(BAR), "adding a word is an unsaved change");

  addWord(view, "no");
  assert.ok(view.getByText("Use at least 4 characters."));
  assert.equal(chipsOf(view).includes("no"), false);
  addWord(view, "   ");
  assert.ok(view.getByText("Use at least 4 characters."));
  addWord(view, "stop");
  assert.ok(view.getByText("That word is already on the list."));
  addWord(view, "n  o");
  assert.ok(view.getByText("Use at least 4 characters."), "spaces fold first");
});

test("stop_word_contract: ONE path. Adding a word goes into the draft, Save sends the whole list, Undo takes it out", async () => {
  const changes = [];
  const saves = [];
  const view = messages({
    onChange: (patch) => changes.push(patch),
    onSave: (patch) => saves.push(patch),
  });
  const defaults = ["Stop", "Unsubscribe", "Remove me", "Yeka", "Emisa"];

  type(view.getByLabelText("Add a word"), "  Hamba  kahle ");
  absent(view.queryByText(BAR), "typing a word is not a change");
  rtl.fireEvent.click(view.getByText("Add word"));
  assert.deepEqual(chipsOf(view).slice(-1), ["Hamba kahle"], "trimmed, folded");
  assert.deepEqual(saves, [], "nothing is saved by adding");
  assert.deepEqual(changes, [{ stopWords: [...defaults, "Hamba kahle"] }]);
  assert.equal(view.getByLabelText("Add a word").value, "", "field cleared");

  // Undo restores the saved list.
  rtl.fireEvent.click(view.getByText("Undo"));
  assert.deepEqual(chipsOf(view), defaults);
  absent(view.queryByText(BAR));
  assert.deepEqual(saves, []);

  // Add two, Save once: the patch is the whole list, in order.
  addWord(view, "Hamba kahle");
  addWord(view, "Phumula");
  await click(view.getByText("Save changes"));
  assert.deepEqual(saves, [
    { stopWords: [...defaults, "Hamba kahle", "Phumula"] },
  ]);
  absent(view.queryByText(BAR));
  // Undo after the save goes back to the saved list, which now has both.
  addWord(view, "Qeda");
  rtl.fireEvent.click(view.getByText("Undo"));
  assert.deepEqual(chipsOf(view), [...defaults, "Hamba kahle", "Phumula"]);
});

test("stop_word_contract: a word the server refuses stays in the draft and its message shows under the field", async () => {
  const view = messages({
    onSave: async () => {
      throw new SettingsSaveError({ stopWords: "That word is not allowed." });
    },
  });
  addWord(view, "Hamba");
  await click(view.getByText("Save changes"));
  assert.ok(view.getByText("That word is not allowed."));
  assert.ok(chipsOf(view).includes("Hamba"));
  assert.ok(view.getByText(BAR));
});

test("stop words: any 4 to 40 characters, apostrophes and hyphens included; duplicates ignore capitals and accent form", () => {
  const view = messages();
  addWord(view, "Don't message me");
  addWord(view, "opt-out");
  addWord(view, "stop!");
  addWord(view, "STOP 2 ALL");
  assert.deepEqual(chipsOf(view).slice(5), [
    "Don't message me",
    "opt-out",
    "stop!",
    "STOP 2 ALL",
  ]);
  absent(view.queryByText("That word is already on the list."));

  // "Déjà" composed, then decomposed (e + combining acute, a + combining grave): the same word.
  addWord(view, "Déjà vu");
  addWord(view, "Déjà vu");
  assert.ok(view.getByText("That word is already on the list."));
  addWord(view, "dÉJÀ VU");
  assert.ok(view.getByText("That word is already on the list."));
  assert.equal(chipsOf(view).length, 10);

  // 40 characters pass, 41 do not; characters are counted, not UTF-16 units.
  addWord(view, "a".repeat(41));
  assert.ok(view.getByText("Use at most 40 characters."));
  addWord(view, "b".repeat(40));
  assert.equal(chipsOf(view).length, 11);
  addWord(view, "\u{1F44B}".repeat(4));
  assert.equal(chipsOf(view).length, 12);
});

test("stop words: a word saved in decomposed form is a duplicate of the same word typed composed", () => {
  const view = rtl.render(
    React.createElement(SettingsMessagesScreen, {
      vm: {
        ...messagesVm,
        stopWords: [...messagesVm.stopWords, "De\u0301ja\u0300 vu"],
      },
    }),
  );
  addWord(view, "D\u00e9j\u00e0 vu");
  assert.ok(view.getByText("That word is already on the list."));
  assert.equal(chipsOf(view).length, 6);
});

test("stop words: the chips have no remove control, so a default word cannot be taken off the list", () => {
  const view = messages();
  addWord(view, "Hamba");
  const list = view.getByRole("list", { name: "Words that stop all messages" });
  assert.equal(list.querySelectorAll("button, a, input, [role]").length, 0);
  assert.deepEqual(
    view.queryAllByRole("button", { name: /remove|delete/i }),
    [],
  );
  assert.equal(chipsOf(view).length, 6);
});

test("stop_word_chips: the board draws no add field", () => {
  const view = rtl.render(
    React.createElement(SettingsMessagesScreen, { vm: messagesFixture }),
  );
  absent(view.queryByLabelText("Add a word"));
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

test("no em-dash in what either screen shows", () => {
  const a = numbers({ vm: numbersFixture });
  assert.equal(a.container.textContent.includes(EM_DASH), false);
  rtl.cleanup();
  const b = messages();
  assert.equal(b.container.textContent.includes(EM_DASH), false);
});
