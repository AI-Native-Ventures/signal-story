// P6-T49: Settings, Rules and timers. The frame (five sections, one unsaved bar) and the sections built here (quiet,
// sending, free previews, plus the two board crops that Phase 4 replaces).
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
  "../../../../../ui-refs/fixtures/admin",
);
const fromFixture = (name) =>
  JSON.parse(readFileSync(path.join(fixtures, `${name}.json`), "utf8"));

const TITLES = [
  "When an owner goes quiet",
  "When a payment fails",
  "Posts we put up for clients",
  "Sending",
  "Free previews from the website",
];
const KEYS = ["quiet", "payment_fails", "posts", "sending", "free_previews"];

/** A section the test controls: it records every call and says what it is told to. */
function fake(index, over = {}) {
  const calls = { save: 0, undo: 0 };
  const state = { dirty: false, fail: undefined };
  return {
    calls,
    state,
    section: {
      key: KEYS[index],
      title: TITLES[index],
      order: index + 1,
      dirty: () => state.dirty,
      save: async () => {
        calls.save += 1;
        if (state.fail) throw state.fail;
        state.dirty = false;
      },
      undo: () => {
        calls.undo += 1;
        state.dirty = false;
      },
      render: () => `body of ${KEYS[index]}`,
      ...over,
    },
  };
}

async function showFrame(sections, props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { RulesFrame } = await import("./RulesFrame.tsx");
  const make = (s, p) =>
    createElement(RulesFrame, { sections: s, ...props, ...p });
  const view = rtl.render(make(sections, {}));
  return {
    ...rtl,
    rerender: (s = sections, p = {}) => view.rerender(make(s, p)),
  };
}

async function showScreen(props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { RulesTimersScreen } = await import("./RulesTimersScreen.tsx");
  const make = (p) =>
    createElement(RulesTimersScreen, {
      vm: fromFixture("SettingsRules"),
      ...props,
      ...p,
    });
  const view = rtl.render(make({}));
  return { ...rtl, rerender: (p) => view.rerender(make(p)) };
}

const field = (t, name) => t.screen.getByRole("textbox", { name });
const type = (t, name, value) =>
  t.fireEvent.change(field(t, name), { target: { value } });
const saveButton = (t) =>
  t.screen.getByRole("button", { name: "Save changes" });
const undoButton = (t) => t.screen.getByRole("button", { name: "Undo" });
const bar = (t) => t.screen.queryByText("You have changes that are not saved.");
const flush = () => new Promise((resolve) => setTimeout(resolve, 0));
/** A click whose async work (a save) finishes inside act(). */
const press = (t, element) =>
  t.act(async () => {
    t.fireEvent.click(element);
    await flush();
  });

test("section order", async () => {
  const { sectionTitles } = await import("./sections.ts");
  const all = [3, 0, 4, 2, 1].map((i) => fake(i).section);
  assert.deepEqual(sectionTitles(all), TITLES);
  const t = await showFrame(all);
  const headings = t.screen
    .getAllByRole("heading", { level: 2 })
    .map((h) => h.textContent)
    .filter((text) => text !== "Rules and timers");
  assert.deepEqual(headings, TITLES);
});

test("quiet and sending values as drawn", () => {
  const vm = fromFixture("SettingsRules");
  assert.deepEqual(vm.quiet, { quietHours: 72, callTries: 3 });
  assert.deepEqual(vm.sending, {
    newChatsPerDay: 30,
    from: "08:00",
    to: "18:00",
  });
});

test("the screen draws the five sections in board order with the values as drawn", async () => {
  const t = await showScreen();
  const headings = t.screen
    .getAllByRole("heading", { level: 2 })
    .map((h) => h.textContent)
    .filter((text) => text !== "Rules and timers");
  assert.deepEqual(headings, TITLES);
  assert.equal(
    field(t, "Hours before an entrepreneur gets the call").value,
    "72",
  );
  assert.equal(field(t, "Calls to try").value, "3");
  assert.equal(field(t, "New chats a day, per number").value, "30");
  assert.equal(field(t, "Sending hours, from").value, "08:00");
  assert.equal(field(t, "Sending hours, to").value, "18:00");
});

test("the bar shows only when a section is dirty, or when the model says so", async () => {
  const a = fake(0);
  const b = fake(3);
  const t = await showFrame([a.section, b.section]);
  assert.ok(!bar(t));
  a.state.dirty = true;
  t.rerender();
  assert.ok(bar(t));
  a.state.dirty = false;
  t.rerender();
  assert.ok(!bar(t));
  const forced = await showFrame([fake(0).section], { unsaved: true });
  assert.ok(bar(forced), "the board draws the bar before any edit");
});

test("Save runs each dirty section once, in board order, and skips the clean ones", async () => {
  const order = [];
  const parts = [3, 0, 2].map((i) =>
    fake(i, {
      save: async () => {
        order.push(KEYS[i]);
      },
    }),
  );
  parts[0].state.dirty = true; // sending
  parts[1].state.dirty = true; // quiet
  // posts stays clean
  const t = await showFrame(parts.map((p) => p.section));
  await press(t, saveButton(t));
  assert.deepEqual(order, ["quiet", "sending"]);
});

test("one failing section keeps the others' edits and says the save failed", async () => {
  const quiet = fake(0);
  const sending = fake(3);
  quiet.state.dirty = true;
  quiet.state.fail = new Error("no");
  sending.state.dirty = true;
  const t = await showFrame([quiet.section, sending.section]);
  await press(t, saveButton(t));
  assert.equal(quiet.calls.save, 1);
  assert.equal(sending.calls.save, 1, "the later section is still saved");
  assert.equal(
    quiet.calls.undo + sending.calls.undo,
    0,
    "nothing is thrown away",
  );
  assert.equal(quiet.state.dirty, true, "the failed section keeps its edit");
  assert.equal(sending.state.dirty, false);
  t.rerender();
  assert.ok(bar(t), "the failed section keeps the bar up");
  assert.ok(t.screen.getByText("Your changes were not saved. Try again."));
});

test("Undo asks every section to undo, clean ones too, and then the bar goes", async () => {
  const a = fake(0);
  const b = fake(3);
  a.state.dirty = true;
  const t = await showFrame([a.section, b.section]);
  assert.ok(bar(t));
  t.fireEvent.click(undoButton(t));
  assert.equal(a.calls.undo, 1);
  assert.equal(b.calls.undo, 1);
  t.rerender();
  assert.ok(!bar(t));
});

test("a second click on Save while one runs does not save twice", async () => {
  let saves = 0;
  let release;
  const slow = fake(0, {
    save: () => {
      saves += 1;
      return new Promise((resolve) => (release = resolve));
    },
  });
  slow.state.dirty = true;
  const t = await showFrame([slow.section]);
  await press(t, saveButton(t));
  await press(t, saveButton(t));
  assert.equal(saves, 1);
  await t.act(async () => {
    release();
    await flush();
  });
});

test("an edit in a real section shows the bar, Save sends that section's patch once, and the bar goes", async () => {
  const saved = [];
  const t = await showScreen({
    onSave: async (patch) => {
      saved.push(patch);
    },
  });
  // the board draws the bar before any edit
  assert.ok(bar(t));
  type(t, "Hours before an entrepreneur gets the call", "48");
  type(t, "New chats a day, per number", "25");
  await press(t, saveButton(t));
  await t.waitFor(() => assert.ok(!bar(t)));
  assert.deepEqual(saved, [
    { quiet: { quietHours: 48 } },
    { sending: { newChatsPerDay: 25 } },
  ]);
});

test("Undo puts every field back to the saved value and hides the bar", async () => {
  const t = await showScreen({});
  type(t, "Calls to try", "5");
  type(t, "Sending hours, from", "09:00");
  assert.equal(field(t, "Calls to try").value, "5");
  t.fireEvent.click(undoButton(t));
  assert.equal(field(t, "Calls to try").value, "3");
  assert.equal(field(t, "Sending hours, from").value, "08:00");
  assert.ok(!bar(t));
});

test("sending hours may only narrow 08:00 to 18:00", async () => {
  const t = await showScreen({});
  type(t, "Sending hours, from", "07:00");
  const from = field(t, "Sending hours, from");
  assert.equal(from.getAttribute("aria-invalid"), "true");
  const message = t.screen.getByText("Start cannot be before 08:00.");
  assert.equal(from.getAttribute("aria-describedby"), message.id);
  type(t, "Sending hours, from", "08:00");
  type(t, "Sending hours, to", "19:00");
  assert.ok(t.screen.getByText("End cannot be after 18:00."));
  type(t, "Sending hours, to", "08:00");
  assert.ok(t.screen.getByText("Start must be before 08:00."));
  type(t, "Sending hours, to", "17:30");
  assert.equal(
    field(t, "Sending hours, to").getAttribute("aria-invalid"),
    null,
  );
  type(t, "Sending hours, from", "9am");
  assert.ok(
    t.screen.getByText(
      "Write the time as hours and minutes, for example 08:00.",
    ),
  );
});

test("a number field refuses letters and out of range counts", async () => {
  const t = await showScreen({});
  type(t, "Hours before an entrepreneur gets the call", "abc");
  assert.ok(t.screen.getByText("Use numbers only"));
  type(t, "Hours before an entrepreneur gets the call", "72");
  type(t, "Calls to try", "11");
  assert.ok(t.screen.getByText("Use a whole number from 1 to 10."));
  type(t, "Calls to try", "10");
  assert.equal(field(t, "Calls to try").getAttribute("aria-invalid"), null);
});

test("Save with a bad field does not send it, still saves the good section, and moves focus to the bad field", async () => {
  const saved = [];
  const t = await showScreen({
    onSave: async (patch) => {
      saved.push(patch);
    },
  });
  type(t, "Calls to try", "99"); // quiet: invalid
  type(t, "New chats a day, per number", "20"); // sending: valid
  await press(t, saveButton(t));
  await t.waitFor(() =>
    assert.equal(
      t.screen.getByText("Your changes were not saved. Try again.") !== null,
      true,
    ),
  );
  assert.deepEqual(saved, [{ sending: { newChatsPerDay: 20 } }]);
  await t.waitFor(() =>
    assert.equal(document.activeElement, field(t, "Calls to try")),
  );
  assert.equal(field(t, "New chats a day, per number").value, "20");
});

test("a server refusal puts its message under the field it names and keeps the edit", async () => {
  const { SettingsSaveError } = await import("../../screens/settingsSave.ts");
  const t = await showScreen({
    onSave: async () => {
      throw new SettingsSaveError({
        newChatsPerDay: "Too many for one number.",
      });
    },
  });
  type(t, "New chats a day, per number", "40");
  await press(t, saveButton(t));
  await t.waitFor(() => t.screen.getByText("Too many for one number."));
  const input = field(t, "New chats a day, per number");
  assert.equal(input.value, "40");
  assert.equal(input.getAttribute("aria-invalid"), "true");
  type(t, "New chats a day, per number", "41");
  assert.ok(!t.screen.queryByText("Too many for one number."));
});

test("the fields follow the view model when it changes under an untouched screen, and an edit in progress stays", async () => {
  const t = await showScreen({});
  const vm = fromFixture("SettingsRules");
  vm.quiet.quietHours = 96;
  t.rerender({ vm });
  assert.equal(
    field(t, "Hours before an entrepreneur gets the call").value,
    "96",
  );
  type(t, "Calls to try", "4");
  const same = fromFixture("SettingsRules");
  same.quiet.quietHours = 96;
  t.rerender({ vm: same });
  assert.equal(field(t, "Calls to try").value, "4");
});

test("switches and pills are named groups, follow the model, and save their own values", async () => {
  const saved = [];
  const t = await showScreen({
    onSave: async (patch) => {
      saved.push(patch);
    },
  });
  const group = t.screen.getByRole("group", {
    name: "Before we build, confirm",
  });
  const both = t.within(group).getByRole("button", {
    name: "WhatsApp and email, with a code each",
  });
  const only = t.within(group).getByRole("button", { name: "WhatsApp only" });
  assert.equal(both.getAttribute("aria-pressed"), "true");
  t.fireEvent.click(both);
  assert.equal(
    both.getAttribute("aria-pressed"),
    "true",
    "the picked pill stays picked",
  );
  t.fireEvent.click(only);
  assert.equal(only.getAttribute("aria-pressed"), "true");
  assert.equal(both.getAttribute("aria-pressed"), "false");
  const post = t.screen.getByRole("switch", {
    name: "Post on the day unless the client says stop",
  });
  assert.equal(post.getAttribute("aria-checked"), "true");
  t.fireEvent.click(post);
  assert.equal(post.getAttribute("aria-checked"), "false");
  const real = t.screen.getByRole("switch", {
    name: /Email addresses that must be real/,
  });
  t.fireEvent.click(real);
  await press(t, saveButton(t));
  await t.waitFor(() => assert.ok(!bar(t)));
  assert.deepEqual(saved, [
    { posts: { postOnTheDay: false } },
    { freePreviews: { confirm: "whatsapp", realEmailsOnly: false } },
  ]);
});

test("every field and switch has its own name", async () => {
  const t = await showScreen({});
  const names = [
    ...t.screen.getAllByRole("textbox"),
    ...t.screen.getAllByRole("switch"),
  ].map(
    (el) => el.getAttribute("aria-label") ?? el.getAttribute("aria-labelledby"),
  );
  assert.equal(new Set(names).size, names.length, names.join(" | "));
  assert.ok(names.every((n) => n && n !== "Value"));
});

test("steps are lists named by their section, and the board's words are all there", async () => {
  const t = await showScreen({});
  const list = t.screen.getByRole("list", { name: "When an owner goes quiet" });
  assert.equal(t.within(list).getAllByRole("listitem").length, 4);
  for (const text of [
    "Offer or preview sent",
    "With no reply, an entrepreneur gets the call",
    "Calls before giving up",
    "The lead is closed",
    "Day 0",
    "The website comes down",
  ]) {
    assert.ok(t.screen.getAllByText(text).length >= 1, text);
  }
});
