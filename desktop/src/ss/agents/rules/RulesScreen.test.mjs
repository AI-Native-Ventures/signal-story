// P6-T46: one agent's Instructions and limits page. The figures as drawn, one level per row, the draft and Undo, the inline
// instruction editor (500 characters, Enter, blur, Escape), the limit fields, and one atomic Save that keeps the edits on failure.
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
/** The fixture with the bar down, so an edit is what brings it up. */
const clean = () => ({ ...fromFixture("AgentRules"), dirty: false });

const BAR = "You have changes that are not saved.";
const FIRST =
  "Give every business its own look. Never reuse a layout from another client.";

async function show(props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { RulesScreen } = await import("./RulesScreen.tsx");
  const make = (p) =>
    createElement(RulesScreen, {
      vm: fromFixture("AgentRules"),
      ...props,
      ...p,
    });
  const view = rtl.render(make({}));
  return { ...rtl, rerender: (p) => view.rerender(make(p)) };
}

/** The editor's field, if one is open (the limits are text boxes too). */
const editorField = (t) =>
  t.screen.queryByRole("textbox", {
    name: /^(Edit instruction|New instruction)/,
  });
/** The words of an instruction as the row draws them (the Edit link repeats them for screen readers only). */
const rowText = (t, text) =>
  t.screen.queryAllByText(text).filter((el) => !el.closest("a"));

const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

test("designer rules as drawn", () => {
  const vm = fromFixture("AgentRules");
  assert.equal(vm.version, 12);
  assert.equal(vm.instructions.length, 7);
  assert.equal(vm.instructions[0].text, FIRST);
  assert.deepEqual(
    vm.mayDo.map((m) => m.label),
    [
      "Build and send a preview",
      "Change a preview when the owner asks",
      "Put a paid website live",
      "Change a live website",
      "Use a photo of a person it cannot identify",
      "Copy another business's logo or design",
      "Promise a price or a discount",
    ],
  );
  assert.deepEqual(
    vm.checks.map((c) => c.label),
    [
      "Photos match the business",
      "Phone number and address are right",
      "Works on a phone",
      "No spelling mistakes",
    ],
  );
  assert.equal(vm.spotCheckEvery, 10);
  assert.deepEqual(
    vm.changes.map((c) => c.date),
    ["3 Dec", "27 Nov", "14 Nov"],
  );
  assert.deepEqual(
    vm.limits.map((l) => [l.label, l.value]),
    [
      ["Previews built at once", "5"],
      ["Tries before holding back", "2"],
      ["Spend on one preview, at most", "R15"],
      ["Spend a day, at most", "R80"],
    ],
  );
});

test("the screen writes what the vm holds", async () => {
  await show();
  const text = document.body.textContent;
  for (const word of [
    "Version 12",
    "Add an instruction",
    "What Designer may do",
    "Checks before sending",
    "A person looks at 1 in 10",
    "Version 10. Checks now hold work back.",
    BAR,
  ]) {
    assert.ok(text.includes(word), word);
  }
});

test("one level per row", async () => {
  const log = [];
  const t = await show({ vm: clean(), onChange: (c) => log.push(c) });
  const group = t.screen.getByRole("radiogroup", {
    name: "How far it may go: Build and send a preview",
  });
  const radios = t.within(group).getAllByRole("radio");
  assert.deepEqual(
    radios.map((r) => r.textContent),
    ["Alone", "Ask first", "Never"],
  );
  const checked = () =>
    radios.filter((r) => r.getAttribute("aria-checked") === "true");
  assert.deepEqual(
    checked().map((r) => r.textContent),
    ["Alone"],
  );
  t.fireEvent.click(radios[2]);
  assert.deepEqual(
    checked().map((r) => r.textContent),
    ["Never"],
  );
  assert.deepEqual(log, [
    { kind: "level", key: "build_preview", level: "never" },
  ]);
  // The other rows are not touched.
  const other = t.screen.getByRole("radiogroup", {
    name: "How far it may go: Change a live website",
  });
  assert.equal(
    t
      .within(other)
      .getAllByRole("radio")
      .filter((r) => r.getAttribute("aria-checked") === "true").length,
    1,
  );
});

test("the arrow keys move a row's level", async () => {
  const log = [];
  const t = await show({ vm: clean(), onChange: (c) => log.push(c) });
  const group = t.screen.getByRole("radiogroup", {
    name: "How far it may go: Build and send a preview",
  });
  const first = t.within(group).getAllByRole("radio")[0];
  first.focus();
  t.fireEvent.keyDown(first, { key: "ArrowRight" });
  assert.deepEqual(log, [
    { kind: "level", key: "build_preview", level: "ask_first" },
  ]);
});

test("dirty and undo", async () => {
  const undone = [];
  const t = await show({ vm: clean(), onUndo: () => undone.push(true) });
  assert.equal(t.screen.queryByText(BAR), null);
  t.fireEvent.click(t.screen.getByRole("link", { name: `Edit ${FIRST}` }));
  const field = t.screen.getByRole("textbox", {
    name: `Edit instruction: ${FIRST}`,
  });
  t.fireEvent.change(field, {
    target: { value: "Always ask the owner first." },
  });
  t.fireEvent.keyDown(field, { key: "Enter" });
  assert.ok(t.screen.getByText(BAR));
  assert.equal(rowText(t, "Always ask the owner first.").length, 1);
  t.fireEvent.click(t.screen.getByRole("button", { name: "Undo" }));
  assert.equal(t.screen.queryByText(BAR), null);
  assert.equal(rowText(t, FIRST).length, 1);
  assert.equal(rowText(t, "Always ask the owner first.").length, 0);
  assert.deepEqual(undone, [true]);
});

test("the board's bar is up from the view model until the first edit or Undo", async () => {
  const t = await show();
  assert.ok(t.screen.getByText(BAR));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Undo" }));
  assert.equal(t.screen.queryByText(BAR), null);
});

test("Edit links have their own names", async () => {
  const t = await show({ vm: clean() });
  const names = t.screen
    .getAllByRole("link")
    .map((l) => l.textContent)
    .filter((n) => n.startsWith("Edit"));
  assert.equal(names.length, 7);
  assert.equal(new Set(names).size, 7);
  assert.equal(names[0], `Edit ${FIRST}`);
});

test("instruction over 500 characters shows the field error and refuses the edit", async () => {
  const log = [];
  const t = await show({ vm: clean(), onChange: (c) => log.push(c) });
  t.fireEvent.click(t.screen.getByRole("link", { name: `Edit ${FIRST}` }));
  const field = t.screen.getByRole("textbox", {
    name: `Edit instruction: ${FIRST}`,
  });
  t.fireEvent.change(field, { target: { value: "x".repeat(501) } });
  const message = t.screen.getByText("Use at most 500 characters.");
  assert.equal(field.getAttribute("aria-invalid"), "true");
  assert.equal(field.getAttribute("aria-describedby"), message.id);
  // Enter is refused: the editor stays, nothing is reported, focus is in the field.
  t.fireEvent.keyDown(field, { key: "Enter" });
  assert.deepEqual(log, []);
  assert.equal(document.activeElement, field);
  assert.equal(t.screen.queryByText(BAR), null);
  // 500 is allowed.
  t.fireEvent.change(field, { target: { value: "x".repeat(500) } });
  assert.equal(t.screen.queryByText("Use at most 500 characters."), null);
  t.fireEvent.keyDown(field, { key: "Enter" });
  assert.equal(log.length, 1);
  assert.equal(log[0].text.length, 500);
});

test("a refused blur keeps the editor and the text", async () => {
  const log = [];
  const t = await show({ vm: clean(), onChange: (c) => log.push(c) });
  t.fireEvent.click(t.screen.getByRole("link", { name: `Edit ${FIRST}` }));
  const field = t.screen.getByRole("textbox", {
    name: `Edit instruction: ${FIRST}`,
  });
  t.fireEvent.change(field, { target: { value: "y".repeat(501) } });
  t.fireEvent.blur(field);
  assert.deepEqual(log, []);
  const again = t.screen.getByRole("textbox", {
    name: `Edit instruction: ${FIRST}`,
  });
  assert.equal(again.value, "y".repeat(501));
  // Another Edit does not take the editor away while it holds an error.
  t.fireEvent.click(
    t.screen.getByRole("link", {
      name: "Edit Build for a phone first. Every site has Call and WhatsApp buttons.",
    }),
  );
  assert.equal(
    t.screen.getAllByRole("textbox", { name: /^Edit instruction/ }).length,
    1,
  );
  assert.equal(document.activeElement, again);
});

test("an empty instruction is refused with a message", async () => {
  const log = [];
  const t = await show({ vm: clean(), onChange: (c) => log.push(c) });
  t.fireEvent.click(t.screen.getByRole("link", { name: `Edit ${FIRST}` }));
  const field = t.screen.getByRole("textbox", {
    name: `Edit instruction: ${FIRST}`,
  });
  t.fireEvent.change(field, { target: { value: "   " } });
  t.fireEvent.keyDown(field, { key: "Enter" });
  assert.equal(rowText(t, "Write the instruction first.").length, 1);
  assert.equal(field.getAttribute("aria-invalid"), "true");
  assert.deepEqual(log, []);
});

test("Enter commits, and reports the new text", async () => {
  const log = [];
  const t = await show({ vm: clean(), onChange: (c) => log.push(c) });
  t.fireEvent.click(t.screen.getByRole("link", { name: `Edit ${FIRST}` }));
  const field = t.screen.getByRole("textbox", {
    name: `Edit instruction: ${FIRST}`,
  });
  t.fireEvent.change(field, { target: { value: "Keep it plain." } });
  t.fireEvent.keyDown(field, { key: "Enter" });
  assert.deepEqual(log, [
    { kind: "instruction", id: "instr-1", text: "Keep it plain." },
  ]);
  assert.equal(editorField(t), null);
  assert.equal(rowText(t, "Keep it plain.").length, 1);
  // Focus goes back to the row's Edit link.
  assert.equal(
    document.activeElement,
    t.screen.getByRole("link", { name: "Edit Keep it plain." }),
  );
});

test("leaving the field commits, and an unchanged field reports nothing", async () => {
  const log = [];
  const t = await show({ vm: clean(), onChange: (c) => log.push(c) });
  t.fireEvent.click(t.screen.getByRole("link", { name: `Edit ${FIRST}` }));
  t.fireEvent.blur(
    t.screen.getByRole("textbox", { name: `Edit instruction: ${FIRST}` }),
  );
  assert.deepEqual(log, []);
  assert.equal(editorField(t), null);
  t.fireEvent.click(t.screen.getByRole("link", { name: `Edit ${FIRST}` }));
  const field = t.screen.getByRole("textbox", {
    name: `Edit instruction: ${FIRST}`,
  });
  t.fireEvent.change(field, { target: { value: "Changed on blur." } });
  t.fireEvent.blur(field);
  assert.deepEqual(log, [
    { kind: "instruction", id: "instr-1", text: "Changed on blur." },
  ]);
});

test("Shift+Enter and Enter on a button inside the editor do not commit", async () => {
  const log = [];
  const t = await show({ vm: clean(), onChange: (c) => log.push(c) });
  t.fireEvent.click(t.screen.getByRole("link", { name: `Edit ${FIRST}` }));
  const field = t.screen.getByRole("textbox", {
    name: `Edit instruction: ${FIRST}`,
  });
  t.fireEvent.change(field, { target: { value: "Two\nlines." } });
  t.fireEvent.keyDown(field, { key: "Enter", shiftKey: true });
  t.fireEvent.keyDown(t.screen.getByRole("button", { name: "Cancel" }), {
    key: "Enter",
  });
  assert.deepEqual(log, []);
  assert.ok(editorField(t));
});

test("Escape cancels the edit", async () => {
  const log = [];
  const t = await show({ vm: clean(), onChange: (c) => log.push(c) });
  t.fireEvent.click(t.screen.getByRole("link", { name: `Edit ${FIRST}` }));
  const field = t.screen.getByRole("textbox", {
    name: `Edit instruction: ${FIRST}`,
  });
  t.fireEvent.change(field, { target: { value: "Never saved." } });
  t.fireEvent.keyDown(field, { key: "Escape" });
  assert.equal(editorField(t), null);
  assert.equal(rowText(t, FIRST).length, 1);
  assert.deepEqual(log, []);
  assert.equal(t.screen.queryByText(BAR), null);
  assert.equal(
    document.activeElement,
    t.screen.getByRole("link", { name: `Edit ${FIRST}` }),
  );
});

test("the Cancel and Done buttons do what Escape and Enter do", async () => {
  const log = [];
  const t = await show({ vm: clean(), onChange: (c) => log.push(c) });
  t.fireEvent.click(t.screen.getByRole("link", { name: `Edit ${FIRST}` }));
  let field = t.screen.getByRole("textbox", {
    name: `Edit instruction: ${FIRST}`,
  });
  t.fireEvent.change(field, { target: { value: "Drop me." } });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Cancel" }));
  assert.deepEqual(log, []);
  assert.equal(rowText(t, FIRST).length, 1);
  t.fireEvent.click(t.screen.getByRole("link", { name: `Edit ${FIRST}` }));
  field = t.screen.getByRole("textbox", {
    name: `Edit instruction: ${FIRST}`,
  });
  t.fireEvent.change(field, { target: { value: "Keep me." } });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Done" }));
  assert.deepEqual(log, [
    { kind: "instruction", id: "instr-1", text: "Keep me." },
  ]);
});

test("a click inside the editor is not a blur commit", async () => {
  const log = [];
  const t = await show({ vm: clean(), onChange: (c) => log.push(c) });
  t.fireEvent.click(t.screen.getByRole("link", { name: `Edit ${FIRST}` }));
  const field = t.screen.getByRole("textbox", {
    name: `Edit instruction: ${FIRST}`,
  });
  t.fireEvent.change(field, { target: { value: "Still typing." } });
  t.fireEvent.blur(field, {
    relatedTarget: t.screen.getByRole("button", { name: "Cancel" }),
  });
  assert.deepEqual(log, []);
  assert.ok(editorField(t));
});

test("Cancel and Done act from their own press even when the browser reports no next focus on blur", async () => {
  const log = [];
  const t = await show({ vm: clean(), onChange: (c) => log.push(c) });
  const open = (words) => {
    t.fireEvent.click(t.screen.getByRole("link", { name: `Edit ${FIRST}` }));
    const field = t.screen.getByRole("textbox", {
      name: `Edit instruction: ${FIRST}`,
    });
    t.fireEvent.change(field, { target: { value: words } });
    return field;
  };
  // Press Cancel: the mouse goes down inside the editor, the field blurs with no related target (a browser that does not
  // focus a button on click), then the click lands. The edit is thrown away, not committed.
  let field = open("Drop me.");
  const cancel = t.screen.getByRole("button", { name: "Cancel" });
  t.fireEvent.mouseDown(cancel);
  t.fireEvent.blur(field, { relatedTarget: null });
  t.fireEvent.mouseUp(cancel);
  t.fireEvent.click(cancel);
  assert.deepEqual(log, []);
  assert.equal(rowText(t, FIRST).length, 1);
  // Press Done the same way: committed once.
  field = open("Keep me.");
  const done = t.screen.getByRole("button", { name: "Done" });
  t.fireEvent.mouseDown(done);
  t.fireEvent.blur(field, { relatedTarget: null });
  t.fireEvent.mouseUp(done);
  t.fireEvent.click(done);
  assert.deepEqual(log, [
    { kind: "instruction", id: "instr-1", text: "Keep me." },
  ]);
});

test("a right-click in the field does not leave the press stuck: clicking away still commits", async () => {
  for (const [name, press] of [
    // A right-click goes down inside the editor and its mouseup is lost to the context menu.
    ["right button", (field, t) => t.fireEvent.mouseDown(field, { button: 2 })],
    // A primary press whose mouseup is lost because a context menu opened over it.
    [
      "primary button then a context menu",
      (field, t) => {
        t.fireEvent.mouseDown(field, { button: 0 });
        t.fireEvent.contextMenu(field);
      },
    ],
  ]) {
    const log = [];
    const t = await show({ vm: clean(), onChange: (c) => log.push(c) });
    t.fireEvent.click(t.screen.getByRole("link", { name: `Edit ${FIRST}` }));
    const field = t.screen.getByRole("textbox", {
      name: `Edit instruction: ${FIRST}`,
    });
    t.fireEvent.change(field, { target: { value: "Right-clicked." } });
    press(field, t);
    t.fireEvent.blur(field, { relatedTarget: null });
    assert.deepEqual(
      log,
      [{ kind: "instruction", id: "instr-1", text: "Right-clicked." }],
      name,
    );
    t.cleanup();
  }
});

test("the press is also let go when the window loses focus or the pointer is cancelled", async () => {
  for (const release of [
    () => window.dispatchEvent(new window.Event("blur")),
    () => document.dispatchEvent(new window.Event("pointercancel")),
  ]) {
    const log = [];
    const t = await show({ vm: clean(), onChange: (c) => log.push(c) });
    t.fireEvent.click(t.screen.getByRole("link", { name: `Edit ${FIRST}` }));
    const field = t.screen.getByRole("textbox", {
      name: `Edit instruction: ${FIRST}`,
    });
    t.fireEvent.change(field, { target: { value: "Let go." } });
    t.fireEvent.mouseDown(field, { button: 0 });
    release();
    t.fireEvent.blur(field, { relatedTarget: null });
    assert.equal(log.length, 1);
    t.cleanup();
  }
});

test("an edit in progress survives the parent sending an equal model", async () => {
  const t = await show({ vm: clean() });
  t.fireEvent.click(t.screen.getByRole("link", { name: `Edit ${FIRST}` }));
  const field = t.screen.getByRole("textbox", {
    name: `Edit instruction: ${FIRST}`,
  });
  t.fireEvent.change(field, { target: { value: "Half written" } });
  t.rerender({ vm: clean() });
  assert.equal(
    t.screen.getByRole("textbox", { name: `Edit instruction: ${FIRST}` }).value,
    "Half written",
  );
});

test("the editor closes when its instruction is no longer on the page", async () => {
  const t = await show({ vm: clean() });
  t.fireEvent.click(t.screen.getByRole("link", { name: `Edit ${FIRST}` }));
  const next = clean();
  next.instructions = next.instructions.slice(1);
  t.rerender({ vm: next });
  assert.equal(editorField(t), null);
  assert.equal(rowText(t, FIRST).length, 0);
});

test("Add an instruction opens an editor and adds one row", async () => {
  const log = [];
  const t = await show({ vm: clean(), onChange: (c) => log.push(c) });
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Add an instruction" }),
  );
  const field = t.screen.getByRole("textbox", { name: "New instruction" });
  assert.equal(document.activeElement, field);
  t.fireEvent.change(field, { target: { value: "Greet the owner by name." } });
  t.fireEvent.keyDown(field, { key: "Enter" });
  assert.deepEqual(log, [{ kind: "add", text: "Greet the owner by name." }]);
  assert.equal(rowText(t, "Greet the owner by name.").length, 1);
  assert.ok(t.screen.getByText(BAR));
  assert.equal(t.screen.getAllByRole("link", { name: /^Edit / }).length, 8);
});

test("an empty new instruction on blur adds nothing", async () => {
  const log = [];
  const t = await show({ vm: clean(), onChange: (c) => log.push(c) });
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Add an instruction" }),
  );
  t.fireEvent.blur(t.screen.getByRole("textbox", { name: "New instruction" }));
  assert.deepEqual(log, []);
  assert.equal(editorField(t), null);
  assert.equal(t.screen.queryByText(BAR), null);
});

test("limits are fields, and a wrong one says so and blocks Save", async () => {
  const log = [];
  const t = await show({ vm: clean(), onChange: (c) => log.push(c) });
  const field = t.screen.getByRole("textbox", {
    name: "Spend on one preview, at most",
  });
  assert.equal(field.value, "R15");
  t.fireEvent.change(field, { target: { value: "R1x" } });
  assert.deepEqual(log, [
    { kind: "limit", key: "spend_per_preview", value: "R1x" },
  ]);
  const message = t.screen.getByText("Use numbers only");
  assert.equal(field.getAttribute("aria-invalid"), "true");
  assert.equal(field.getAttribute("aria-describedby"), message.id);
  const save = t.screen.getByRole("button", { name: "Save changes" });
  assert.equal(save.getAttribute("aria-disabled"), "true");
  t.fireEvent.change(field, { target: { value: "R20" } });
  assert.equal(t.screen.queryByText("Use numbers only"), null);
  assert.notEqual(
    t.screen
      .getByRole("button", { name: "Save changes" })
      .getAttribute("aria-disabled"),
    "true",
  );
});

test("a message the server sent shows under its field, blocks Save and goes when the field is edited", async () => {
  const vm = {
    ...clean(),
    errors: { spend_per_day: "That is more than the daily cap." },
  };
  vm.dirty = true;
  const t = await show({ vm });
  const field = t.screen.getByRole("textbox", { name: "Spend a day, at most" });
  assert.equal(rowText(t, "That is more than the daily cap.").length, 1);
  assert.equal(field.getAttribute("aria-invalid"), "true");
  assert.equal(
    t.screen
      .getByRole("button", { name: "Save changes" })
      .getAttribute("aria-disabled"),
    "true",
  );
  t.fireEvent.change(field, { target: { value: "R70" } });
  assert.equal(t.screen.queryByText("That is more than the daily cap."), null);
});

test("a limit field has one accessible name and its visible label is not a second stop", async () => {
  const t = await show({ vm: clean() });
  const vm = clean();
  for (const row of vm.limits) {
    // Exactly one control carries the name, and it is the field.
    const named = t.screen.getAllByRole("textbox", { name: row.label });
    assert.equal(named.length, 1, row.label);
    // The words drawn beside it are hidden from assistive technology: no text node outside the field answers to the name.
    const echoes = t.screen
      .queryAllByText(row.label)
      .filter((el) => el.getAttribute("aria-hidden") !== "true");
    assert.deepEqual(echoes, [], row.label);
  }
});

test("each check and the spot check is a switch that reports", async () => {
  const log = [];
  const t = await show({ vm: clean(), onChange: (c) => log.push(c) });
  const photos = t.screen.getByRole("switch", {
    name: "Photos match the business",
  });
  assert.equal(photos.getAttribute("aria-checked"), "true");
  t.fireEvent.click(photos);
  assert.equal(photos.getAttribute("aria-checked"), "false");
  const spot = t.screen.getByRole("switch", {
    name: "A person looks at 1 in 10",
  });
  t.fireEvent.click(spot);
  assert.deepEqual(log, [
    { kind: "check", key: "photos_match", on: false },
    { kind: "spotCheck", on: false },
  ]);
  assert.ok(t.screen.getByText(BAR));
});

test("Save sends every edit in one call", async () => {
  const saves = [];
  const t = await show({ vm: clean(), onSave: (draft) => saves.push(draft) });
  t.fireEvent.click(
    t
      .within(
        t.screen.getByRole("radiogroup", {
          name: "How far it may go: Put a paid website live",
        }),
      )
      .getByRole("radio", { name: "Ask first" }),
  );
  t.fireEvent.change(
    t.screen.getByRole("textbox", { name: "Tries before holding back" }),
    { target: { value: "3" } },
  );
  t.fireEvent.click(t.screen.getByRole("switch", { name: "Works on a phone" }));
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Add an instruction" }),
  );
  const added = t.screen.getByRole("textbox", { name: "New instruction" });
  t.fireEvent.change(added, { target: { value: "One more." } });
  t.fireEvent.keyDown(added, { key: "Enter" });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Save changes" }));
  await flush();
  assert.equal(saves.length, 1);
  const [draft] = saves;
  assert.equal(
    draft.mayDo.find((m) => m.key === "put_live").level,
    "ask_first",
  );
  assert.equal(
    draft.limits.find((l) => l.key === "tries_before_hold").value,
    "3",
  );
  assert.equal(draft.checks.find((c) => c.key === "works_on_phone").on, false);
  assert.equal(draft.instructions.length, 8);
  assert.equal(draft.instructions[7].text, "One more.");
  assert.equal(draft.spotCheckOn, true);
});

test("Save is refused while a field has an error", async () => {
  const saves = [];
  const t = await show({ vm: clean(), onSave: (d) => saves.push(d) });
  t.fireEvent.change(
    t.screen.getByRole("textbox", { name: "Previews built at once" }),
    { target: { value: "five" } },
  );
  t.fireEvent.click(t.screen.getByRole("button", { name: "Save changes" }));
  await flush();
  assert.deepEqual(saves, []);
});

test("a failed Save keeps the edits and the bar, says so, and can be tried again", async () => {
  let attempts = 0;
  const t = await show({
    vm: clean(),
    onSave: async () => {
      attempts += 1;
      if (attempts === 1) throw new Error("offline");
    },
  });
  t.fireEvent.change(
    t.screen.getByRole("textbox", { name: "Previews built at once" }),
    { target: { value: "6" } },
  );
  t.fireEvent.click(t.screen.getByRole("button", { name: "Save changes" }));
  await t.screen.findByText("That did not go through. Try again.");
  assert.equal(
    t.screen.getByRole("textbox", { name: "Previews built at once" }).value,
    "6",
  );
  assert.ok(t.screen.getByText(BAR));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Save changes" }));
  await flush();
  assert.equal(attempts, 2);
  assert.equal(
    t.screen.queryByText("That did not go through. Try again."),
    null,
  );
});

test("a second click on Save while one is in flight sends nothing more", async () => {
  let calls = 0;
  let release;
  const t = await show({
    vm: clean(),
    onSave: () => {
      calls += 1;
      return new Promise((resolve) => {
        release = resolve;
      });
    },
  });
  t.fireEvent.change(
    t.screen.getByRole("textbox", { name: "Previews built at once" }),
    { target: { value: "7" } },
  );
  const save = t.screen.getByRole("button", { name: "Save changes" });
  t.fireEvent.click(save);
  t.fireEvent.click(save);
  assert.equal(calls, 1);
  release();
  await flush();
});

test("a new saved model starts the draft again", async () => {
  const t = await show({ vm: clean() });
  t.fireEvent.change(
    t.screen.getByRole("textbox", { name: "Previews built at once" }),
    { target: { value: "9" } },
  );
  const next = clean();
  next.version = 13;
  next.limits[0].value = "8";
  t.rerender({ vm: next });
  assert.equal(
    t.screen.getByRole("textbox", { name: "Previews built at once" }).value,
    "8",
  );
  assert.ok(t.screen.getByText("Version 13"));
  assert.equal(t.screen.queryByText(BAR), null);
});

test("the header: Version, Talk, Pause, the On switch and the other tabs report", async () => {
  const log = [];
  const t = await show({
    vm: clean(),
    onTab: (tab) => log.push(`tab:${tab}`),
    onTalk: () => log.push("talk"),
    onPause: () => log.push("pause"),
    onToggleOn: (on) => log.push(`on:${on}`),
  });
  const version = t.screen.getByRole("link", { name: "Version 12" });
  assert.equal(version.getAttribute("href"), "#agent/designer/history");
  t.fireEvent.click(version);
  t.fireEvent.click(t.screen.getByRole("link", { name: "Talk to Designer" }));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Pause" }));
  t.fireEvent.click(t.screen.getByRole("link", { name: "Work" }));
  t.fireEvent.click(
    t.screen.getByRole("link", { name: "Instructions and limits" }),
  );
  t.fireEvent.click(t.screen.getByRole("switch", { name: "On" }));
  assert.deepEqual(log, [
    "tab:history",
    "talk",
    "pause",
    "tab:work",
    "on:false",
  ]);
});

test("a modified click on Version is left to the browser", async () => {
  const log = [];
  const t = await show({ vm: clean(), onTab: (tab) => log.push(tab) });
  t.fireEvent.click(t.screen.getByRole("link", { name: "Version 12" }), {
    metaKey: true,
  });
  assert.deepEqual(log, []);
});
