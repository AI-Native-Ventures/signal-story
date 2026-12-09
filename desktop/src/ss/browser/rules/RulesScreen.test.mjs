// P6-T11: the Browser rules screen. The look is checked by the board pixel check
// (pnpm -C desktop test:screens --grep BrowserRules); this is what the screen promises and what a person does.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";
import { parseGap } from "./RulesScreen.vm.ts";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});
const readJson = (name) =>
  JSON.parse(
    readFileSync(
      fileURLToPath(
        new URL(
          `../../../../../ui-refs/fixtures/admin/${name}.json`,
          import.meta.url,
        ),
      ),
      "utf8",
    ),
  );
const fixture = readJson("BrowserRules");
const fromFixture = () => structuredClone(fixture);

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

async function show(props) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { RulesScreen } = await import("./RulesScreen.tsx");
  const view = rtl.render(createElement(RulesScreen, props));
  const rerender = (next) => view.rerender(createElement(RulesScreen, next));
  return { ...rtl, container: view.container, rerender };
}

const golden = readJson("browser-rules.golden");

test("rules table comes from the golden file, 8 rows in order", () => {
  assert.deepEqual(
    fromFixture().table.map((r) => r.key),
    golden.rows.map((r) => r.key),
  );
  assert.equal(fromFixture().table.length, 8);
  // Words and decisions are the golden file's own, not retyped.
  for (const [row, g] of fromFixture().table.map((r, i) => [
    r,
    golden.rows[i],
  ])) {
    assert.equal(row.label, g.board_wording);
    assert.equal(row.example, g.board_example);
    assert.equal(row.decision, g.decision);
  }
});

test("gap text parsing", () => {
  assert.deepEqual(parseGap("2 to 5"), { min: 2, max: 5 });
  assert.deepEqual(parseGap("5 to 2"), { error: "order" });
  assert.deepEqual(parseGap("x"), { error: "format" });
  assert.deepEqual(parseGap("3 to 3"), { min: 3, max: 3 });
  assert.deepEqual(parseGap(" 10  TO  20 "), { min: 10, max: 20 });
  assert.deepEqual(parseGap("2-5"), { error: "format" });
});

test("the table says what happens to each action, in the golden order, with row headers", async () => {
  const t = await show({ vm: fromFixture() });
  const table = t.screen.getByRole("table", {
    name: "What an agent may do in the browser",
  });
  const rows = [...table.querySelectorAll("tbody tr")].map((r) => [
    r.querySelector("th").textContent,
    r.lastElementChild.textContent,
  ]);
  assert.deepEqual(rows, [
    ["Read a page", "Goes ahead"],
    ["Fill in, without sending", "Goes ahead"],
    ["Send, post or schedule", "Asks you, until trusted on that site"],
    ["Change settings", "Asks you every time"],
    ["Delete", "Asks you every time"],
    ["Buy a website address", "Goes ahead"],
    ["Pay any other way", "Never. Hands you the tab."],
    ["Passwords, codes, robot checks", "Never. Hands you the tab."],
  ]);
});

test("the four checks and the line under the last one", async () => {
  const t = await show({ vm: fromFixture() });
  const card = t.screen
    .getByRole("heading", { name: "Checked before anything is posted" })
    .closest("section");
  assert.equal(card.querySelectorAll("li").length, 4);
  assert.ok(
    card.textContent.includes(
      "If a button has moved, the agent stops and asks",
    ),
  );
});

const gap = (t) =>
  t.screen.getByRole("textbox", {
    name: "Gap between two posts, as a range in minutes",
  });
const start = (t) =>
  t.screen.getByRole("textbox", { name: "Start of the working hours" });
const days = (t) =>
  t.screen.getByRole("textbox", { name: "Days to keep the pictures" });

test("the gap field reports minutes for 2 to 5 style text and shows the field error for 5 to 2 and x", async () => {
  const patches = [];
  const t = await show({ vm: fromFixture(), onChange: (p) => patches.push(p) });
  t.fireEvent.change(gap(t), { target: { value: "3 to 8" } });
  assert.deepEqual(patches, [{ pace: { gapMinutes: { min: 3, max: 8 } } }]);
  t.fireEvent.change(gap(t), { target: { value: "5 to 2" } });
  assert.equal(gap(t).getAttribute("aria-invalid"), "true");
  assert.equal(
    document.getElementById(gap(t).getAttribute("aria-describedby"))
      .textContent,
    "The first number must be the smaller one",
  );
  t.fireEvent.change(gap(t), { target: { value: "x" } });
  assert.equal(gap(t).getAttribute("aria-invalid"), "true");
  assert.equal(
    document.getElementById(gap(t).getAttribute("aria-describedby"))
      .textContent,
    "Write it like 2 to 5",
  );
  assert.equal(patches.length, 1);
  t.fireEvent.change(gap(t), { target: { value: "2 to 5" } });
  assert.equal(gap(t).getAttribute("aria-invalid"), null);
  assert.equal(patches.length, 1, "back to the saved value is not a change");
});

test("the start of the working hours must be a time and before the end", async () => {
  const patches = [];
  const t = await show({ vm: fromFixture(), onChange: (p) => patches.push(p) });
  t.fireEvent.change(start(t), { target: { value: "09:30" } });
  assert.deepEqual(patches, [{ pace: { workFrom: "09:30" } }]);
  t.fireEvent.change(start(t), { target: { value: "19:00" } });
  assert.equal(start(t).getAttribute("aria-invalid"), "true");
  t.fireEvent.change(start(t), { target: { value: "9am" } });
  assert.equal(start(t).getAttribute("aria-invalid"), "true");
  assert.equal(patches.length, 1);
  assert.ok(t.container.textContent.includes("and 18:00"));
});

test("days to keep takes a whole number from 1 to 365", async () => {
  const patches = [];
  const t = await show({ vm: fromFixture(), onChange: (p) => patches.push(p) });
  t.fireEvent.change(days(t), { target: { value: "30" } });
  t.fireEvent.change(days(t), { target: { value: "400" } });
  t.fireEvent.change(days(t), { target: { value: "0" } });
  assert.deepEqual(patches, [{ proof: { days: 30 } }]);
  assert.equal(days(t).getAttribute("aria-invalid"), "true");
});

test("each switch reports the value it asks for and follows the view model", async () => {
  const patches = [];
  const vm = fromFixture();
  const t = await show({ vm, onChange: (p) => patches.push(p) });
  const cases = [
    ["One job on a site at a time", { pace: { oneJobAtATime: false } }],
    [/^Schedule the week ahead/, { pace: { scheduleAhead: false } }],
    ["Keep a picture of every step", { proof: { keep: false } }],
    [
      "Save the link to the live post on the client's post",
      { proof: { saveLink: false } },
    ],
  ];
  for (const [name, patch] of cases) {
    const sw = t.screen.getByRole("switch", { name });
    assert.equal(sw.getAttribute("aria-checked"), "true", String(name));
    t.fireEvent.click(sw);
    assert.deepEqual(patches.at(-1), patch, String(name));
  }
  assert.equal(patches.length, 4);
  const next = fromFixture();
  next.pace.oneJobAtATime = false;
  t.rerender({ vm: next });
  assert.equal(
    t.screen
      .getByRole("switch", { name: "One job on a site at a time" })
      .getAttribute("aria-checked"),
    "false",
  );
});

test("typed text is kept when the view model is rebuilt equal, and replaced when it really changes", async () => {
  const t = await show({ vm: fromFixture() });
  t.fireEvent.change(gap(t), { target: { value: "4 to 9" } });
  t.rerender({ vm: fromFixture() });
  assert.equal(gap(t).value, "4 to 9");
  const next = fromFixture();
  next.pace.gapText = "1 to 2";
  t.rerender({ vm: next });
  assert.equal(gap(t).value, "1 to 2");
});
