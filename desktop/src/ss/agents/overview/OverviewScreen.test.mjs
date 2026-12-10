// P6-T12: the Agents overview. The figures as drawn, and what a person does: open an agent, pause all (asks first), switch a
// feed tab, flip an agent's On switch. The look is checked by the board pixel check (test:screens --grep Agents).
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

/** Every key of `subset` is in `actual` with an equal value. */
function matches(actual, subset) {
  for (const [key, value] of Object.entries(subset)) {
    assert.deepEqual(actual[key], value, key);
  }
}

async function show(props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { OverviewScreen } = await import("./OverviewScreen.tsx");
  const make = (p) =>
    createElement(OverviewScreen, {
      vm: fromFixture("Agents"),
      ...props,
      ...p,
    });
  const view = rtl.render(make({}));
  return { ...rtl, rerender: (p) => view.rerender(make(p)) };
}

const agentTable = (t) =>
  t.within(t.screen.getByRole("table", { name: "Agents today" }));

test("tiles as drawn", () => {
  const vm = fromFixture("Agents");
  matches(vm.tiles, {
    jobsDone: 269,
    withoutPersonPercent: 99,
    handedOver: 2,
    costCents: 8800,
    costPerClientCents: 200,
  });
});

test("seven agents in board order with the drawn figures", () => {
  const vm = fromFixture("Agents");
  assert.deepEqual(
    vm.agents.map((a) => a.name),
    [
      "Scout",
      "Messenger",
      "Designer",
      "Support",
      "Success",
      "Publisher",
      "Bookkeeper",
    ],
  );
  assert.deepEqual(
    vm.agents.map((a) => a.doneToday),
    [60, 44, 5, 23, 8, 126, 3],
  );
  assert.deepEqual(
    vm.agents.map((a) => a.withoutPersonPercent),
    [100, 100, 80, 96, 100, 100, 100],
  );
  assert.deepEqual(
    vm.agents.map((a) => a.handedOver),
    [0, 0, 1, 1, 0, 0, 0],
  );
  assert.deepEqual(
    vm.agents.map((a) => a.costCents),
    [900, 600, 4100, 800, 400, 1900, 100],
  );
  assert.equal(
    vm.agents.reduce((sum, a) => sum + a.costCents, 0),
    vm.tiles.costCents,
  );
  assert.deepEqual(
    vm.agents.map((a) => a.chip),
    [
      "running",
      "done",
      "needs_person",
      "needs_person",
      "running",
      "done",
      "running",
    ],
  );
});

test("feed tabs", () => {
  const vm = fromFixture("Agents");
  assert.deepEqual(vm.feed.counts, { everything: 265, problems: 3 });
  matches(vm.feed.rows[0], {
    time: "09:52",
    agent: "Support",
    what: "Handed over",
    text: "Kasi Coals asks for a lower price.",
  });
});

test("the screen writes the figures the way the board does", async () => {
  const t = await show();
  const text = document.body.textContent;
  for (const word of [
    "269",
    "99%",
    "R88",
    "R2 a client",
    "Both still open",
    "R600",
    "1 to 6 of 265",
  ]) {
    assert.ok(text.includes(word), word);
  }
  assert.equal(
    agentTable(t).getAllByRole("row").length,
    8,
    "header and seven agents",
  );
});

test("row click opens that agent once; a modified click does not", async () => {
  const opened = [];
  const t = await show({ onOpenAgent: (slug) => opened.push(slug) });
  const link = agentTable(t).getByRole("link", { name: /^Designer/ });
  t.fireEvent.click(link, { metaKey: true });
  t.fireEvent.click(link, { ctrlKey: true });
  assert.deepEqual(opened, [], "Cmd and Ctrl click are left to the browser");
  t.fireEvent.click(link);
  assert.deepEqual(opened, ["designer"]);
});

test("a strip card opens its agent too", async () => {
  const opened = [];
  const t = await show({ onOpenAgent: (slug) => opened.push(slug) });
  t.fireEvent.click(
    t.screen.getByRole("link", { name: /^Support.*23 chats$/ }),
  );
  assert.deepEqual(opened, ["support"]);
});

test("Pause all asks first: nothing is called until the dialog is confirmed", async () => {
  let paused = 0;
  const t = await show({ onPauseAll: () => (paused += 1) });
  assert.equal(t.screen.queryByRole("dialog"), null);
  t.fireEvent.click(t.screen.getByRole("button", { name: "Pause all" }));
  const dialog = t.screen.getByRole("dialog");
  assert.equal(paused, 0, "opening the dialog pauses nothing");
  t.fireEvent.click(t.within(dialog).getByRole("button", { name: "Cancel" }));
  assert.equal(paused, 0, "Cancel pauses nothing");
  assert.equal(t.screen.queryByRole("dialog"), null);
  t.fireEvent.click(t.screen.getByRole("button", { name: "Pause all" }));
  t.fireEvent.click(
    t
      .within(t.screen.getByRole("dialog"))
      .getByRole("button", { name: "Pause all" }),
  );
  assert.equal(paused, 1);
  assert.equal(
    t.screen.queryByRole("dialog"),
    null,
    "the dialog closes after the confirm",
  );
});

test("a feed chip asks for its tab; the open chip asks for nothing", async () => {
  const tabs = [];
  const t = await show({ onFeedTab: (tab) => tabs.push(tab) });
  const everything = t.screen.getByRole("button", { name: /^Everything/ });
  const problems = t.screen.getByRole("button", { name: /^Problems/ });
  assert.equal(everything.getAttribute("aria-pressed"), "true");
  assert.equal(problems.getAttribute("aria-pressed"), "false");
  t.fireEvent.click(everything);
  assert.deepEqual(tabs, []);
  t.fireEvent.click(problems);
  assert.deepEqual(tabs, ["problems"]);
  // The open tab follows the view model, not the click.
  assert.equal(everything.getAttribute("aria-pressed"), "true");
  const vm = fromFixture("Agents");
  vm.feed.tab = "problems";
  vm.feed.rows = vm.feed.rows.slice(0, 1);
  t.rerender({ vm });
  assert.equal(
    t.screen
      .getByRole("button", { name: /^Problems/ })
      .getAttribute("aria-pressed"),
    "true",
  );
  assert.equal(
    t.screen
      .getByRole("button", { name: /^Everything/ })
      .getAttribute("aria-pressed"),
    "false",
  );
  assert.equal(
    t.screen.queryByText("Preview for Jozi Glass."),
    null,
    "rows come from the view model",
  );
});

test("Previous and Next report the direction", async () => {
  const pages = [];
  const t = await show({ onFeedPage: (d) => pages.push(d) });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Next" }));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Previous" }));
  assert.deepEqual(pages, ["next", "previous"]);
});

test("an On switch reports its agent and follows the view model", async () => {
  const calls = [];
  const t = await show({ onToggleAgent: (slug, on) => calls.push([slug, on]) });
  const sw = t.screen.getByRole("switch", { name: "Messenger on or off" });
  assert.equal(sw.getAttribute("aria-checked"), "true");
  t.fireEvent.click(sw);
  assert.deepEqual(calls, [["messenger", false]]);
  assert.equal(
    sw.getAttribute("aria-checked"),
    "true",
    "it moves only when the view model says so",
  );
  const vm = fromFixture("Agents");
  vm.agents.find((a) => a.slug === "messenger").on = false;
  t.rerender({ vm });
  assert.equal(
    t.screen
      .getByRole("switch", { name: "Messenger on or off" })
      .getAttribute("aria-checked"),
    "false",
  );
});

test("the handed-over caption follows the count", async () => {
  const vm = fromFixture("Agents");
  vm.tiles.handedOver = 3;
  vm.tiles.stillOpen = 1;
  const t = await show({ vm });
  assert.ok(document.body.textContent.includes("1 still open"));
  assert.ok(!document.body.textContent.includes("Both still open"));
  t.cleanup();
  const none = fromFixture("Agents");
  none.tiles.handedOver = 0;
  none.tiles.stillOpen = 0;
  await show({ vm: none });
  assert.ok(!document.body.textContent.includes("still open"));
});

test("the caption: both open, a number, or nothing, from one rule", async () => {
  const { handedOverCaption } = await import("./OverviewScreen.vm.ts");
  assert.deepEqual(handedOverCaption(2, 2), { key: "bothOpen", count: 2 });
  assert.deepEqual(handedOverCaption(5, 2), { key: "stillOpen", count: 2 });
  assert.deepEqual(handedOverCaption(2, 1), { key: "stillOpen", count: 1 });
  assert.equal(handedOverCaption(2, 0), undefined);
  assert.equal(handedOverCaption(0, 0), undefined);
});

test("Today asks for another day", async () => {
  const picks = [];
  const t = await show({ onPickDay: () => picks.push("day") });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Today" }));
  assert.deepEqual(picks, ["day"]);
});

test("each agent row names its agent in table mode, and the table has one row header per agent", async () => {
  const t = await show();
  const heads = agentTable(t).getAllByRole("rowheader");
  assert.equal(heads.length, fromFixture("Agents").agents.length);
});
