// P6-T47: one agent's Work tab. The figures and rows as drawn, the three filters, Open on each row, and the shared header.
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
  const { WorkScreen } = await import("./WorkScreen.tsx");
  const make = (p) =>
    createElement(WorkScreen, { vm: fromFixture("AgentWork"), ...props, ...p });
  const view = rtl.render(make({}));
  return { ...rtl, rerender: (p) => view.rerender(make(p)) };
}

test("work tiles and rows as drawn", () => {
  const vm = fromFixture("AgentWork");
  assert.deepEqual(vm.tiles, {
    jobsToday: 5,
    withoutPerson: 4,
    heldBack: { count: 1, business: "Zodwa Hair Studio" },
    usualTime: "26 min",
  });
  assert.deepEqual(vm.counts, { today: 5, heldBack: 1, week: 29 });
  assert.deepEqual(
    vm.rows.map((r) => [r.business, r.started, r.took, r.state]),
    [
      ["Jozi Glass", "09:40", null, "Running"],
      ["Mpho Catering", "09:14", "24 min", "Sent"],
      ["Zodwa Hair Studio", "08:30", "31 min", "Held back"],
      ["Corner Bakery", "09:50", "3 min", "Done"],
      ["Royal Funeral Services", "07:55", "12 min", "Done"],
    ],
  );
});

test("the screen writes the figures and a table with a row header per job", async () => {
  const t = await show();
  const text = document.body.textContent;
  for (const word of [
    "Jobs today",
    "Finished without a person",
    "Usual time for a preview",
    "26 min",
  ]) {
    assert.ok(text.includes(word), word);
  }
  const table = t.screen.getByRole("table", { name: "Jobs" });
  const headers = t.within(table).getAllByRole("rowheader");
  assert.deepEqual(
    headers.map((h) => h.textContent),
    [
      "Jozi Glass",
      "Mpho Catering",
      "Zodwa Hair Studio",
      "Corner Bakery",
      "Royal Funeral Services",
    ],
  );
  // A running job has no time yet: the cell says so, and the badge says what it is doing.
  const running = headers[0].closest("tr");
  assert.ok(running.textContent.includes("Running"));
  assert.ok(running.textContent.includes("Building"));
  assert.ok(headers[2].closest("tr").textContent.includes("Held back"));
  // No empty data cell.
  for (const cell of t.within(table).getAllByRole("cell")) {
    assert.notEqual(cell.textContent.trim(), "");
  }
});

test("the held back tile names the business, and goes without when none is given", async () => {
  const t = await show();
  const before = t.screen.getAllByText("Zodwa Hair Studio").length;
  const vm = fromFixture("AgentWork");
  vm.tiles.heldBack = { count: 0 };
  t.rerender({ vm });
  assert.equal(t.screen.getAllByText("Zodwa Hair Studio").length, before - 1);
});

test("three filters in a named group: the open one is pressed, another reports", async () => {
  const log = [];
  const t = await show({ onFilter: (tab) => log.push(tab) });
  const group = t.screen.getByRole("group", { name: "Show jobs" });
  const chips = t.within(group).getAllByRole("button");
  assert.deepEqual(
    chips.map((c) => c.textContent),
    ["Today5", "Held back1", "This week29"],
  );
  assert.deepEqual(
    chips.map((c) => c.getAttribute("aria-pressed")),
    ["true", "false", "false"],
  );
  t.fireEvent.click(chips[0]);
  assert.deepEqual(log, []);
  t.fireEvent.click(chips[1]);
  t.fireEvent.click(chips[2]);
  assert.deepEqual(log, ["held_back", "week"]);
  // The chip does not move on its own: the model decides.
  assert.equal(chips[1].getAttribute("aria-pressed"), "false");
});

test("the rows and the open chip follow the view model", async () => {
  const t = await show();
  const vm = fromFixture("AgentWork");
  vm.tab = "held_back";
  vm.rows = vm.rows.filter((r) => r.state === "Held back");
  t.rerender({ vm });
  const group = t.screen.getByRole("group", { name: "Show jobs" });
  assert.equal(
    t
      .within(group)
      .getByRole("button", { name: /^Held back/ })
      .getAttribute("aria-pressed"),
    "true",
  );
  const table = t.screen.getByRole("table", { name: "Jobs" });
  assert.equal(t.within(table).getAllByRole("rowheader").length, 1);
});

test("Open on each row is a link named for its job and a plain click reports it", async () => {
  const opened = [];
  const t = await show({ onOpenJob: (id) => opened.push(id) });
  const table = t.screen.getByRole("table", { name: "Jobs" });
  const links = t.within(table).getAllByRole("link");
  assert.deepEqual(
    links.map((l) => l.textContent),
    [
      "Open Jozi Glass",
      "Open Mpho Catering",
      "Open Zodwa Hair Studio",
      "Open Corner Bakery",
      "Open Royal Funeral Services",
    ],
  );
  assert.equal(links[2].getAttribute("href"), "#job/job-zodwa");
  for (const link of links) t.fireEvent.click(link);
  assert.deepEqual(opened, [
    "job-jozi",
    "job-mpho",
    "job-zodwa",
    "job-corner",
    "job-royal-funeral",
  ]);
});

test("a modified click on Open is left to the browser", async () => {
  const opened = [];
  const t = await show({ onOpenJob: (id) => opened.push(id) });
  t.fireEvent.click(t.screen.getByRole("link", { name: "Open Jozi Glass" }), {
    metaKey: true,
  });
  t.fireEvent.click(t.screen.getByRole("link", { name: "Open Jozi Glass" }), {
    ctrlKey: true,
  });
  assert.deepEqual(opened, []);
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
  t.fireEvent.click(t.screen.getByRole("link", { name: "History" }));
  t.fireEvent.click(t.screen.getByRole("link", { name: "Work" }));
  assert.deepEqual(log, ["on:false", "pause", "talk", "tab:history"]);
});
