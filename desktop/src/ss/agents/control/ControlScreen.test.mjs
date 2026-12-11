// P6-T07: Agents, budgets and schedules. The figures as drawn, the defaults, the cap field error, the draft with Undo and one
// Save, the live Test mode switch, and the pure rules (validate, applyChange, patchOf). The look is the board pixel check
// (test:screens --grep AgentsControl).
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
    Node: dom.window.Node,
    KeyboardEvent: dom.window.KeyboardEvent,
    MouseEvent: dom.window.MouseEvent,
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

const BAR = "You have changes that are not saved.";
const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

async function show(props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { ControlScreen } = await import("./ControlScreen.tsx");
  const make = (p) =>
    createElement(ControlScreen, {
      vm: fromFixture("AgentsControl"),
      ...props,
      ...p,
    });
  const view = rtl.render(make({}));
  return { ...rtl, rerender: (p) => view.rerender(make(p)) };
}

const capField = (t, name) =>
  t.screen.getByRole("textbox", { name: `${name}: jobs a day` });

test("totals as drawn", async () => {
  const vm = fromFixture("AgentsControl");
  assert.deepEqual(
    vm.agents.map((a) => a.dailyCap),
    [100, 90, 10, 60, 20, 200, 10],
  );
  assert.equal(
    vm.agents.reduce((s, a) => s + a.dailyCap, 0),
    490,
  );
  assert.deepEqual(
    vm.agents.map((a) => a.doneToday),
    [60, 44, 5, 23, 8, 126, 3],
  );
  assert.deepEqual(
    vm.agents.map((a) => a.slug),
    [
      "scout",
      "messenger",
      "designer",
      "support",
      "success",
      "publisher",
      "bookkeeper",
    ],
  );
  for (const [key, value] of Object.entries({
    jobsToday: 269,
    allowed: 490,
    jobsMonth: 5640,
    cappedThisMonth: 0,
    perClientPerDay: 6,
  })) {
    assert.equal(vm.totals[key], value, key);
  }
});

test("warn percent and retries defaults", async () => {
  const { emptyVm } = await import("./ControlScreen.vm.ts");
  assert.deepEqual([emptyVm().warnPercent, emptyVm().retries], [80, 2]);
});

test("the screen writes what the board writes", async () => {
  const t = await show();
  const text = document.body.textContent;
  for (const word of [
    "Agents",
    "Test mode is off",
    "Budgets and schedules",
    "Jobs today",
    "269",
    "Of 490 allowed",
    "Jobs this month",
    "5,640",
    "Stopped at a cap this month",
    "Jobs for each client",
    "6 a day",
    "Research. Finds businesses worth contacting",
    "Accounts. Collects payments and sends invoices",
    "This computer",
    "Office Mac mini",
    "Weekdays, 06:00 to 08:00",
    "When an owner says Build it",
    "Sundays, 18:00",
    "126",
    "At a cap",
    "Pauses and tells me",
    "Keeps going",
    "Warn me at",
    "When an agent fails",
    "Try again",
    "Put it in Needs a person",
    "Skip it",
    "Tell me on WhatsApp",
    "Agents do the work but send nothing",
    "No messages, no charges, no live websites",
  ]) {
    assert.ok(text.includes(word), word);
  }
  // The board draws no bar: nothing is edited.
  assert.equal(t.screen.queryByText(BAR), null);
  assert.equal(capField(t, "Scout").value, "100");
  assert.equal(capField(t, "Publisher").value, "200");
  assert.equal(
    t.screen.getByRole("textbox", { name: "Warn me at" }).value,
    "80",
  );
  assert.equal(t.screen.getByRole("textbox", { name: "Try again" }).value, "2");
});

test("a cap below 1 shows the field error and Save is disabled", async () => {
  const changes = [];
  const t = await show({ onChange: (c) => changes.push(c) });
  t.fireEvent.change(capField(t, "Designer"), { target: { value: "0" } });
  const field = capField(t, "Designer");
  const message = t.screen.getByText("Use numbers only");
  assert.equal(field.getAttribute("aria-invalid"), "true");
  assert.equal(field.getAttribute("aria-describedby"), message.id);
  assert.ok(t.screen.getByText(BAR));
  const save = () => t.screen.getByRole("button", { name: "Save changes" });
  assert.equal(save().getAttribute("aria-disabled"), "true");
  assert.deepEqual(changes, [{ kind: "cap", slug: "designer", value: "0" }]);
  // Other fields are not blamed.
  assert.equal(capField(t, "Scout").getAttribute("aria-invalid"), null);
  // Fixing it brings Save back.
  t.fireEvent.change(capField(t, "Designer"), { target: { value: "12" } });
  assert.equal(t.screen.queryByText("Use numbers only"), null);
  assert.equal(save().getAttribute("aria-disabled"), null);
});

test("empty, letters, decimals, and out of range numbers are refused", async () => {
  const { validate, toDraft, applyChange } = await import(
    "./ControlScreen.vm.ts"
  );
  const base = toDraft(fromFixture("AgentsControl"));
  const bad = (change) =>
    Object.keys(validate(applyChange(base, change))).length > 0;
  for (const value of ["", " ", "abc", "1.5", "-3", "0", "00", "10001"]) {
    assert.ok(bad({ kind: "cap", slug: "scout", value }), `cap ${value}`);
  }
  for (const value of ["1", " 12 ", "10000"]) {
    assert.ok(!bad({ kind: "cap", slug: "scout", value }), `cap ${value}`);
  }
  for (const value of ["", "0", "101", "x"]) {
    assert.ok(bad({ kind: "warnPercent", value }), `warn ${value}`);
  }
  for (const value of ["1", "100"]) {
    assert.ok(!bad({ kind: "warnPercent", value }), `warn ${value}`);
  }
  for (const value of ["", "6", "-1", "1.5"]) {
    assert.ok(bad({ kind: "retries", value }), `retries ${value}`);
  }
  for (const value of ["0", "5"]) {
    assert.ok(!bad({ kind: "retries", value }), `retries ${value}`);
  }
});

test("every edit is reported and brings the bar up", async () => {
  const cases = [
    [
      (t) =>
        t.fireEvent.change(capField(t, "Scout"), { target: { value: "120" } }),
      { kind: "cap", slug: "scout", value: "120" },
    ],
    [
      (t) =>
        t.fireEvent.click(
          t.screen.getByRole("switch", { name: "Messenger on or off" }),
        ),
      { kind: "agentOn", slug: "messenger", on: false },
    ],
    [
      (t) =>
        t.fireEvent.click(
          t.screen.getByRole("button", { name: "Keeps going" }),
        ),
      { kind: "atCap", value: "continue" },
    ],
    [
      (t) =>
        t.fireEvent.change(
          t.screen.getByRole("textbox", { name: "Warn me at" }),
          { target: { value: "90" } },
        ),
      { kind: "warnPercent", value: "90" },
    ],
    [
      (t) =>
        t.fireEvent.change(
          t.screen.getByRole("textbox", { name: "Try again" }),
          { target: { value: "3" } },
        ),
      { kind: "retries", value: "3" },
    ],
    [
      (t) =>
        t.fireEvent.click(t.screen.getByRole("button", { name: "Skip it" })),
      { kind: "then", value: "skip" },
    ],
    [
      (t) =>
        t.fireEvent.click(
          t.screen.getByRole("switch", { name: "Tell me on WhatsApp" }),
        ),
      { kind: "alertWhatsApp", on: false },
    ],
  ];
  for (const [act, expected] of cases) {
    const log = [];
    const t = await show({ onChange: (c) => log.push(c) });
    assert.equal(t.screen.queryByText(BAR), null);
    act(t);
    assert.deepEqual(log, [expected]);
    assert.ok(t.screen.getByText(BAR), JSON.stringify(expected));
    t.cleanup();
  }
});

test("the choices show the picked one and an unchanged pick reports nothing", async () => {
  const log = [];
  const t = await show({ onChange: (c) => log.push(c) });
  const pressed = (name) =>
    t.screen.getByRole("button", { name }).getAttribute("aria-pressed");
  assert.equal(pressed("Pauses and tells me"), "true");
  assert.equal(pressed("Keeps going"), "false");
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Pauses and tells me" }),
  );
  assert.deepEqual(log, []);
  assert.equal(t.screen.queryByText(BAR), null);
  t.fireEvent.click(t.screen.getByRole("button", { name: "Keeps going" }));
  assert.equal(pressed("Pauses and tells me"), "false");
  assert.equal(pressed("Keeps going"), "true");
  assert.equal(pressed("Put it in Needs a person"), "true");
});

test("Undo puts every field back and hides the bar", async () => {
  const undone = [];
  const t = await show({ onUndo: () => undone.push(true) });
  t.fireEvent.change(capField(t, "Scout"), { target: { value: "5" } });
  t.fireEvent.click(t.screen.getByRole("switch", { name: "Scout on or off" }));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Skip it" }));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Undo" }));
  assert.equal(t.screen.queryByText(BAR), null);
  assert.equal(capField(t, "Scout").value, "100");
  assert.equal(
    t.screen
      .getByRole("switch", { name: "Scout on or off" })
      .getAttribute("aria-checked"),
    "true",
  );
  assert.equal(
    t.screen
      .getByRole("button", { name: "Put it in Needs a person" })
      .getAttribute("aria-pressed"),
    "true",
  );
  assert.deepEqual(undone, [true]);
});

test("Save sends everything on the page in one call, and the bar goes", async () => {
  const sent = [];
  const t = await show({ onSave: (d) => sent.push(d) });
  t.fireEvent.change(capField(t, "Designer"), { target: { value: "12" } });
  t.fireEvent.click(
    t.screen.getByRole("switch", { name: "Support on or off" }),
  );
  t.fireEvent.click(t.screen.getByRole("button", { name: "Save changes" }));
  await flush();
  assert.equal(sent.length, 1);
  const draft = sent[0];
  assert.equal(draft.agents.length, 7);
  assert.deepEqual(draft.agents[2], { slug: "designer", cap: "12", on: true });
  assert.deepEqual(draft.agents[3], { slug: "support", cap: "60", on: false });
  assert.equal(draft.atCap, "pause");
  assert.equal(draft.warnPercent, "80");
  assert.equal(draft.retries, "2");
  // The bar goes once the Save has finished (it is not a failed Save: the edits became the saved copy).
  await t.waitFor(() => assert.ok(t.screen.queryByText(BAR) === null));
  assert.equal(capField(t, "Designer").value, "12");
});

test("a blocked Save sends nothing", async () => {
  const sent = [];
  const t = await show({ onSave: (d) => sent.push(d) });
  t.fireEvent.change(capField(t, "Designer"), { target: { value: "0" } });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Save changes" }));
  await flush();
  assert.deepEqual(sent, []);
});

test("a refused Save keeps the edits and the bar, and says so", async () => {
  const { SettingsSaveError } = await import("../../screens/settingsSave.ts");
  const t = await show({
    onSave: () => {
      throw new SettingsSaveError({ "cap:scout": "Too many" });
    },
  });
  t.fireEvent.change(capField(t, "Scout"), { target: { value: "150" } });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Save changes" }));
  await t.screen.findByText("Too many");
  assert.ok(t.screen.getByText(BAR));
  assert.equal(capField(t, "Scout").value, "150");
  // Editing the field takes the server's message away.
  t.fireEvent.change(capField(t, "Scout"), { target: { value: "151" } });
  assert.ok(t.screen.queryByText("Too many") === null);

  // A refusal that names no field is said by the bar itself.
  t.cleanup();
  const failed = await show({
    onSave: () => {
      throw new Error("network");
    },
  });
  failed.fireEvent.click(
    failed.screen.getByRole("switch", { name: "Tell me on WhatsApp" }),
  );
  failed.fireEvent.click(
    failed.screen.getByRole("button", { name: "Save changes" }),
  );
  await failed.screen.findByText("Your changes were not saved. Try again.");
  assert.ok(failed.screen.getByText(BAR));
});

test("a new view model replaces the draft, an equal one leaves an edit alone", async () => {
  const t = await show();
  t.fireEvent.change(capField(t, "Scout"), { target: { value: "77" } });
  // The live counters move under the page: the edit stays.
  const moved = fromFixture("AgentsControl");
  moved.totals.jobsToday = 270;
  moved.agents[0].doneToday = 61;
  t.rerender({ vm: moved });
  assert.equal(capField(t, "Scout").value, "77");
  assert.ok(t.screen.getByText("270"));
  // A saved cap changes: the draft starts again from it.
  const saved = fromFixture("AgentsControl");
  saved.agents[0].dailyCap = 110;
  t.rerender({ vm: saved });
  assert.equal(capField(t, "Scout").value, "110");
  assert.equal(t.screen.queryByText(BAR), null);
});

test("the model can bring the bar up before any edit", async () => {
  const vm = { ...fromFixture("AgentsControl"), dirty: true };
  const t = await show({ vm });
  assert.ok(t.screen.getByText(BAR));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Undo" }));
  assert.equal(t.screen.queryByText(BAR), null);
});

test("test mode is live: on at once, off asks first, never in the draft", async () => {
  const log = [];
  const t = await show({ onTestMode: (on) => log.push(on) });
  const lead = t.screen.getByRole("switch", { name: "On or off" });
  t.fireEvent.click(lead);
  assert.deepEqual(log, [true]);
  assert.equal(t.screen.queryByText(BAR), null);

  t.cleanup();
  const on = fromFixture("AgentsControl");
  on.testMode.on = true;
  const live = await show({ vm: on, onTestMode: (v) => log.push(v) });
  assert.ok(live.screen.getByRole("link", { name: "Test mode is on" }));
  live.fireEvent.click(live.screen.getByRole("switch", { name: "On or off" }));
  assert.deepEqual(log, [true]);
  assert.ok(live.screen.getByRole("dialog"));
  live.fireEvent.click(
    live.screen.getByRole("button", { name: "Turn it off" }),
  );
  assert.deepEqual(log, [true, false]);
  assert.equal(live.screen.queryByText(BAR), null);
});

test("each agent's own test mode switch reports its id", async () => {
  const log = [];
  const vm = fromFixture("AgentsControl");
  vm.testMode.perAgent = [{ id: "scout", name: "Scout", testMode: false }];
  const t = await show({ vm, onAgentTestMode: (id, on) => log.push([id, on]) });
  t.fireEvent.click(
    t.screen.getByRole("switch", { name: "Test mode for Scout" }),
  );
  assert.deepEqual(log, [["scout", true]]);
});

test("opening an agent is a plain left click on its name", async () => {
  const log = [];
  const t = await show({ onOpenAgent: (slug) => log.push(slug) });
  t.fireEvent.click(t.screen.getByRole("link", { name: /^Scout/ }));
  assert.deepEqual(log, ["scout"]);
});

test("patchOf names only what changed, by the server's names", async () => {
  const { toDraft, applyChange, patchOf } = await import(
    "./ControlScreen.vm.ts"
  );
  const base = toDraft(fromFixture("AgentsControl"));
  assert.deepEqual(patchOf(base, base), {});
  let draft = applyChange(base, {
    kind: "cap",
    slug: "designer",
    value: " 12 ",
  });
  draft = applyChange(draft, { kind: "agentOn", slug: "support", on: false });
  draft = applyChange(draft, { kind: "atCap", value: "continue" });
  draft = applyChange(draft, { kind: "warnPercent", value: "90" });
  draft = applyChange(draft, { kind: "retries", value: "0" });
  draft = applyChange(draft, { kind: "then", value: "skip" });
  draft = applyChange(draft, { kind: "alertWhatsApp", on: false });
  assert.deepEqual(patchOf(base, draft), {
    agents: [
      { slug: "designer", dailyJobCap: 12, on: true },
      { slug: "support", dailyJobCap: 60, on: false },
    ],
    settings: {
      "budgets.pause_at_cap": false,
      "budgets.warn_percent": 90,
      "failures.retries": 0,
      "failures.then_needs_person": false,
      "failures.alert_whatsapp": false,
    },
  });
  // An edit that names an agent not on the page changes nothing.
  assert.deepEqual(
    applyChange(base, { kind: "cap", slug: "nobody", value: "1" }),
    base,
  );
});
