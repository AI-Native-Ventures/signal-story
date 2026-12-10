// P6-T47: one agent's History tab. Its weeks and the changes to its instructions as drawn, and the shared header.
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

async function show(props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { HistoryScreen } = await import("./HistoryScreen.tsx");
  const make = (p) =>
    createElement(HistoryScreen, {
      vm: fromFixture("AgentHistory"),
      ...props,
      ...p,
    });
  const view = rtl.render(make({}));
  return { ...rtl, rerender: (p) => view.rerender(make(p)) };
}

test("history weeks as drawn", () => {
  const vm = fromFixture("AgentHistory");
  assert.deepEqual(
    vm.weeks.map((w) => [
      w.weekOf,
      w.jobs,
      w.withoutPersonPercent,
      w.heldBack,
      w.paidPercent,
      w.costCents,
    ]),
    [
      ["1 December", 29, 90, 3, 38, 26100],
      ["24 November", 24, 88, 3, 35, 21400],
      ["17 November", 19, 84, 3, 31, 17000],
      ["10 November", 12, 75, 3, 25, 10900],
    ],
  );
  assert.deepEqual(
    vm.changes.map((c) => c.date),
    ["5 Dec", "28 Nov", "14 Nov"],
  );
});

test("the table writes each week with its week as the row header", async () => {
  const t = await show();
  const table = t.screen.getByRole("table", { name: "Week by week" });
  assert.deepEqual(
    t
      .within(table)
      .getAllByRole("columnheader")
      .map((h) => h.textContent),
    [
      "Week of",
      "Jobs",
      "Without a person",
      "Held back",
      "Owners who paid",
      "Cost",
    ],
  );
  const rows = t.within(table).getAllByRole("row").slice(1);
  assert.deepEqual(
    rows.map((row) => Array.from(row.children).map((c) => c.textContent)),
    [
      ["1 December", "29", "90%", "3", "38%", "R261"],
      ["24 November", "24", "88%", "3", "35%", "R214"],
      ["17 November", "19", "84%", "3", "31%", "R170"],
      ["10 November", "12", "75%", "3", "25%", "R109"],
    ],
  );
  assert.deepEqual(
    t
      .within(table)
      .getAllByRole("rowheader")
      .map((h) => h.textContent),
    ["1 December", "24 November", "17 November", "10 November"],
  );
});

test("the changes are listed under their heading", async () => {
  const t = await show();
  const card = t.screen.getByRole("region", {
    name: "Changes to its instructions",
  });
  const items = t.within(card).getAllByRole("listitem");
  assert.deepEqual(
    items.map((i) => i.textContent),
    [
      "5 DecYou: never use stock photos of people.",
      "28 NovYou: prices only from the owner's own page.",
      "14 NovYou: phone layout first.",
    ],
  );
});

test("the screen follows a new view model", async () => {
  const t = await show();
  const vm = fromFixture("AgentHistory");
  vm.weeks = vm.weeks.slice(0, 1);
  vm.changes = [];
  t.rerender({ vm });
  const table = t.screen.getByRole("table", { name: "Week by week" });
  assert.equal(t.within(table).getAllByRole("rowheader").length, 1);
  assert.equal(t.screen.queryByText("You: phone layout first."), null);
});

test("the header: On, Pause, Talk and the other tabs report; this tab does not", async () => {
  const log = [];
  const t = await show({
    onToggleOn: (on) => log.push(`on:${on}`),
    onPause: () => log.push("pause"),
    onTalk: () => log.push("talk"),
    onTab: (tab) => log.push(`tab:${tab}`),
  });
  t.fireEvent.click(t.screen.getByRole("switch", { name: "On" }));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Pause" }));
  t.fireEvent.click(t.screen.getByRole("link", { name: "Talk to Designer" }));
  t.fireEvent.click(t.screen.getByRole("link", { name: "Work" }));
  t.fireEvent.click(t.screen.getByRole("link", { name: "History" }));
  assert.deepEqual(log, ["on:false", "pause", "talk", "tab:work"]);
});
