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

const invalid = await import("./useSectionDraft.ts");

/** A section the test controls: it records every call and says what it is told to. */
function fake(index, over = {}) {
  const { SectionInvalid } = invalid;
  const calls = { save: 0, settle: 0, undo: 0, refuse: [] };
  const state = { dirty: false, invalid: false };
  return {
    calls,
    state,
    section: {
      key: KEYS[index],
      title: TITLES[index],
      order: index + 1,
      dirty: () => state.dirty,
      save: () => {
        calls.save += 1;
        if (state.invalid) throw new SectionInvalid();
        return { [KEYS[index]]: { changed: true } };
      },
      settle: () => {
        calls.settle += 1;
        state.dirty = false;
      },
      refuse: (error) => calls.refuse.push(error),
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

test("Save asks each dirty section once, in board order, skips clean ones, and writes once with the joined patch", async () => {
  const order = [];
  const parts = [3, 0, 2].map((i) =>
    fake(i, {
      save: () => {
        order.push(KEYS[i]);
        return { [KEYS[i]]: { n: i } };
      },
    }),
  );
  parts[0].state.dirty = true; // sending
  parts[1].state.dirty = true; // quiet
  // posts stays clean
  const writes = [];
  const t = await showFrame(
    parts.map((p) => p.section),
    { onSave: (patch) => writes.push(patch) },
  );
  await press(t, saveButton(t));
  assert.deepEqual(order, ["quiet", "sending"]);
  assert.deepEqual(writes, [{ quiet: { n: 0 }, sending: { n: 3 } }]);
  assert.equal(parts[0].calls.settle + parts[1].calls.settle, 2);
  assert.equal(parts[2].calls.settle, 0);
});

test("a section with an error means nothing is sent and every edit is kept", async () => {
  const quiet = fake(0);
  const sending = fake(3);
  quiet.state.dirty = true;
  quiet.state.invalid = true;
  sending.state.dirty = true;
  const writes = [];
  const t = await showFrame([quiet.section, sending.section], {
    onSave: (patch) => writes.push(patch),
  });
  await press(t, saveButton(t));
  assert.deepEqual(writes, [], "not even the good section is written");
  assert.equal(quiet.calls.settle + sending.calls.settle, 0);
  assert.equal(quiet.calls.undo + sending.calls.undo, 0);
  assert.equal(quiet.state.dirty && sending.state.dirty, true);
  t.rerender();
  assert.ok(bar(t));
  assert.ok(t.screen.getByText("Your changes were not saved. Try again."));
});

test("a refused write tells every dirty section, settles none, and keeps every edit", async () => {
  const quiet = fake(0);
  const sending = fake(3);
  const clean = fake(4);
  quiet.state.dirty = true;
  sending.state.dirty = true;
  const refusal = new Error("server said no");
  const t = await showFrame([quiet.section, sending.section, clean.section], {
    onSave: async () => {
      throw refusal;
    },
  });
  await press(t, saveButton(t));
  assert.deepEqual(quiet.calls.refuse, [refusal]);
  assert.deepEqual(sending.calls.refuse, [refusal]);
  assert.deepEqual(
    clean.calls.refuse,
    [],
    "a clean section has nothing to refuse",
  );
  assert.equal(quiet.calls.settle + sending.calls.settle, 0);
  assert.equal(quiet.state.dirty && sending.state.dirty, true);
  t.rerender();
  assert.ok(t.screen.getByText("Your changes were not saved. Try again."));
});

test("with no onSave a Save with edits is refused: nothing is settled", async () => {
  const quiet = fake(0);
  quiet.state.dirty = true;
  const t = await showFrame([quiet.section]);
  await press(t, saveButton(t));
  assert.equal(quiet.calls.settle, 0);
  assert.equal(quiet.calls.refuse.length, 1);
  t.rerender();
  assert.ok(t.screen.getByText("Your changes were not saved. Try again."));
});

test("a section whose save breaks (not a field error) is logged, sends nothing and shows the failed bar", async () => {
  const logged = [];
  const original = console.error;
  console.error = (...args) => logged.push(args);
  try {
    const broken = fake(0, {
      save: () => {
        throw new TypeError("boom");
      },
    });
    broken.state.dirty = true;
    const good = fake(3);
    good.state.dirty = true;
    const writes = [];
    const t = await showFrame([broken.section, good.section], {
      onSave: (patch) => writes.push(patch),
    });
    await press(t, saveButton(t));
    assert.deepEqual(writes, []);
    assert.equal(logged.length, 1);
    assert.match(String(logged[0][0]), /quiet/);
    assert.ok(logged[0][1] instanceof TypeError);
    t.rerender();
    assert.ok(t.screen.getByText("Your changes were not saved. Try again."));
  } finally {
    console.error = original;
  }
});

test("a field error is the person's to fix: it is not logged", async () => {
  const logged = [];
  const original = console.error;
  console.error = (...args) => logged.push(args);
  try {
    const bad = fake(0);
    bad.state.dirty = true;
    bad.state.invalid = true;
    const t = await showFrame([bad.section], { onSave: () => {} });
    await press(t, saveButton(t));
    assert.deepEqual(logged, []);
    t.rerender();
    assert.ok(t.screen.getByText("Your changes were not saved. Try again."));
  } finally {
    console.error = original;
  }
});

test("two Save presses before the screen is drawn again make one write", async () => {
  let writes = 0;
  const part = fake(0);
  part.state.dirty = true;
  const t = await showFrame([part.section], {
    onSave: () => {
      writes += 1;
      return new Promise(() => {});
    },
  });
  const button = saveButton(t);
  // Both clicks land in one batch: the button has not been redrawn as busy, so only the handler's own guard stops the second.
  await t.act(() => {
    t.fireEvent.click(button);
    t.fireEvent.click(button);
  });
  assert.equal(writes, 1);
  assert.equal(part.calls.save, 1);
});

test("Save with only the model's bar up and no edits writes nothing and hides the bar", async () => {
  const writes = [];
  const t = await showFrame([fake(0).section], {
    unsaved: true,
    onSave: (patch) => writes.push(patch),
  });
  await press(t, saveButton(t));
  assert.deepEqual(writes, []);
  assert.ok(!bar(t));
});

test("Undo asks every section to undo, clean ones too, calls onUndo once after them, and then the bar goes", async () => {
  const a = fake(0);
  const b = fake(3);
  a.state.dirty = true;
  const seen = [];
  const t = await showFrame([a.section, b.section], {
    onUndo: () => seen.push([a.calls.undo, b.calls.undo]),
  });
  assert.ok(bar(t));
  t.fireEvent.click(undoButton(t));
  assert.equal(a.calls.undo, 1);
  assert.equal(b.calls.undo, 1);
  assert.deepEqual(seen, [[1, 1]], "onUndo runs once, after every section");
  t.rerender();
  assert.ok(!bar(t));
});

test("a second click on Save while one runs does not write twice", async () => {
  let writes = 0;
  let release;
  const slow = fake(0);
  slow.state.dirty = true;
  const t = await showFrame([slow.section], {
    onSave: () => {
      writes += 1;
      return new Promise((resolve) => (release = resolve));
    },
  });
  await press(t, saveButton(t));
  await press(t, saveButton(t));
  assert.equal(writes, 1);
  assert.equal(slow.calls.save, 1);
  await t.act(async () => {
    release();
    await flush();
  });
  assert.equal(slow.calls.settle, 1);
});

test("edits in two sections: Save sends one patch holding both, once, and the bar goes", async () => {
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
    { quiet: { quietHours: 48 }, sending: { newChatsPerDay: 25 } },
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

test("a bad field in one section: nothing is saved, every edit is kept, and focus moves to the bad field", async () => {
  const saved = [];
  const t = await showScreen({
    onSave: async (patch) => {
      saved.push(patch);
    },
  });
  type(t, "Calls to try", "99"); // quiet: invalid
  type(t, "New chats a day, per number", "20"); // sending: valid
  await press(t, saveButton(t));
  assert.ok(t.screen.getByText("Your changes were not saved. Try again."));
  assert.deepEqual(saved, [], "not even the good section is written");
  await t.waitFor(() =>
    assert.equal(document.activeElement, field(t, "Calls to try")),
  );
  assert.equal(field(t, "Calls to try").value, "99");
  assert.equal(field(t, "New chats a day, per number").value, "20");
  assert.ok(bar(t));
  // Fix the bad field: the next Save writes both sections together.
  type(t, "Calls to try", "5");
  await press(t, saveButton(t));
  await t.waitFor(() => assert.ok(!bar(t)));
  assert.deepEqual(saved, [
    { quiet: { callTries: 5 }, sending: { newChatsPerDay: 20 } },
  ]);
});

test("a server refusal saves nothing, keeps every edit, and puts its message under the field it names", async () => {
  const { SettingsSaveError } = await import("../../screens/settingsSave.ts");
  const saved = [];
  let refuse = true;
  const t = await showScreen({
    onSave: async (patch) => {
      if (refuse)
        throw new SettingsSaveError({
          newChatsPerDay: "Too many for one number.",
        });
      saved.push(patch);
    },
  });
  type(t, "Hours before an entrepreneur gets the call", "48");
  type(t, "New chats a day, per number", "40");
  await press(t, saveButton(t));
  await t.waitFor(() => t.screen.getByText("Too many for one number."));
  const input = field(t, "New chats a day, per number");
  assert.equal(input.value, "40");
  assert.equal(input.getAttribute("aria-invalid"), "true");
  assert.equal(
    field(t, "Hours before an entrepreneur gets the call").value,
    "48",
  );
  assert.ok(bar(t), "the bar stays: both edits are still unsaved");
  assert.deepEqual(saved, []);
  type(t, "New chats a day, per number", "41");
  assert.ok(!t.screen.queryByText("Too many for one number."));
  refuse = false;
  await press(t, saveButton(t));
  await t.waitFor(() => assert.ok(!bar(t)));
  assert.deepEqual(saved, [
    { quiet: { quietHours: 48 }, sending: { newChatsPerDay: 41 } },
  ]);
});

test("with no onSave the screen never shows an edit as saved", async () => {
  const t = await showScreen({});
  type(t, "Calls to try", "5");
  await press(t, saveButton(t));
  assert.ok(bar(t));
  assert.ok(t.screen.getByText("Your changes were not saved. Try again."));
  assert.equal(field(t, "Calls to try").value, "5");
});

test("Undo on the screen calls onUndo once", async () => {
  let undone = 0;
  const t = await showScreen({ onUndo: () => (undone += 1) });
  type(t, "Calls to try", "5");
  t.fireEvent.click(undoButton(t));
  assert.equal(undone, 1);
  assert.equal(field(t, "Calls to try").value, "3");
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

test("an edit made while a save is pending survives the model catching up, and stays unsaved", async () => {
  let release;
  const writes = [];
  const t = await showScreen({
    onSave: (patch) => {
      writes.push(patch);
      return new Promise((resolve) => (release = resolve));
    },
  });
  type(t, "Calls to try", "5");
  await press(t, saveButton(t)); // the save of calls 5 is pending
  assert.equal(writes.length, 1);
  type(t, "Hours before an entrepreneur gets the call", "48"); // typed while it is pending
  // The model catches up to what was saved (calls 5), and still has 72 hours.
  const vm = fromFixture("SettingsRules");
  vm.quiet.callTries = 5;
  t.rerender({ vm });
  assert.equal(
    field(t, "Hours before an entrepreneur gets the call").value,
    "48",
  );
  assert.equal(field(t, "Calls to try").value, "5");
  await t.act(async () => {
    release();
    await flush();
  });
  assert.equal(
    field(t, "Hours before an entrepreneur gets the call").value,
    "48",
  );
  assert.ok(bar(t), "the typed hours are still unsaved");
  // Undo puts back what the model says: 72 hours, 5 calls.
  t.fireEvent.click(undoButton(t));
  assert.equal(
    field(t, "Hours before an entrepreneur gets the call").value,
    "72",
  );
  assert.equal(field(t, "Calls to try").value, "5");
});

test("the next Save after that sends only what is still unsaved", async () => {
  const writes = [];
  let release;
  const slow = (patch) => {
    writes.push(patch);
    return new Promise((resolve) => (release = resolve));
  };
  const quick = async (patch) => {
    writes.push(patch);
  };
  const caughtUp = fromFixture("SettingsRules");
  caughtUp.quiet.callTries = 5;
  const t = await showScreen({ onSave: slow });
  type(t, "Calls to try", "5");
  await press(t, saveButton(t));
  type(t, "Hours before an entrepreneur gets the call", "48");
  t.rerender({ vm: caughtUp, onSave: slow });
  await t.act(async () => {
    release();
    await flush();
  });
  t.rerender({ vm: caughtUp, onSave: quick });
  await press(t, saveButton(t));
  assert.deepEqual(writes, [
    { quiet: { callTries: 5 } },
    { quiet: { quietHours: 48 } },
  ]);
});

for (const order of [
  "the model's echo arrives before the save resolves",
  "the save resolves before the model's echo arrives",
]) {
  test(`a field typed back to its old value while a save is pending keeps it: ${order}`, async () => {
    const writes = [];
    let release;
    const t = await showScreen({
      onSave: (patch) => {
        writes.push(patch);
        return writes.length === 1
          ? new Promise((resolve) => (release = resolve))
          : undefined;
      },
    });
    type(t, "Calls to try", "5");
    await press(t, saveButton(t)); // calls 5 is sent and pending
    type(t, "Calls to try", "3"); // typed back to the value it had before the save
    const echo = fromFixture("SettingsRules");
    echo.quiet.callTries = 5;
    const settle = () =>
      t.act(async () => {
        release();
        await flush();
      });
    if (order.startsWith("the model's echo")) {
      t.rerender({ vm: echo });
      await settle();
    } else {
      await settle();
      t.rerender({ vm: echo });
    }
    assert.equal(field(t, "Calls to try").value, "3");
    assert.ok(bar(t), "the typed 3 is unsaved");
    await press(t, saveButton(t));
    await t.waitFor(() => assert.ok(!bar(t)));
    assert.deepEqual(writes, [
      { quiet: { callTries: 5 } },
      { quiet: { callTries: 3 } },
    ]);
  });
}

test("an edit that a save covered takes the model's value when the model changes later", async () => {
  const t = await showScreen({ onSave: async () => {} });
  type(t, "Calls to try", "5");
  await press(t, saveButton(t));
  await t.waitFor(() => assert.ok(!bar(t)));
  const other = fromFixture("SettingsRules");
  other.quiet.callTries = 7; // another person changed it
  t.rerender({ vm: other, onSave: async () => {} });
  assert.equal(field(t, "Calls to try").value, "7");
  assert.ok(!bar(t));
});

test("pills and the free previews switch are named, follow the model, and save their own values", async () => {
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
  const real = t.screen.getByRole("switch", {
    name: /Email addresses that must be real/,
  });
  t.fireEvent.click(real);
  await press(t, saveButton(t));
  await t.waitFor(() => assert.ok(!bar(t)));
  assert.deepEqual(saved, [
    { freePreviews: { confirm: "whatsapp", realEmailsOnly: false } },
  ]);
});

test("the two Phase 4 sections are drawn as the board shows them and nothing in them edits, marks a change or is sent", async () => {
  const saved = [];
  const t = await showScreen({
    onSave: async (patch) => {
      saved.push(patch);
    },
  });
  // The model's bar is up (as the board draws it); an edit elsewhere takes over, then everything is undone.
  const post = t.screen.getByRole("switch", {
    name: "Post on the day unless the client says stop",
  });
  const approve = t.screen.getByRole("switch", {
    name: "Clients can switch to approve every post first",
  });
  t.fireEvent.click(post);
  t.fireEvent.click(approve);
  assert.equal(post.getAttribute("aria-checked"), "true");
  assert.equal(approve.getAttribute("aria-checked"), "true");
  // Announced as read only, so assistive technology does not offer a working switch.
  assert.equal(post.getAttribute("aria-readonly"), "true");
  assert.equal(approve.getAttribute("aria-readonly"), "true");
  const retry = field(t, "Days until the card is tried again");
  assert.equal(retry.value, "3");
  assert.ok(retry.readOnly);
  t.fireEvent.change(retry, { target: { value: "9" } });
  assert.equal(retry.value, "3");
  // Save on the model's bar with nothing edited writes nothing and never mentions these sections.
  await press(t, saveButton(t));
  assert.deepEqual(saved, []);
  assert.ok(!bar(t));
  // An edit in a real section: the patch has no key for the crops.
  type(t, "Calls to try", "4");
  await press(t, saveButton(t));
  await t.waitFor(() => assert.ok(!bar(t)));
  assert.deepEqual(saved, [{ quiet: { callTries: 4 } }]);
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
