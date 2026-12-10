// P6-T08: How much they ask. The rows and figures as drawn, and the three controls: a row's mode, the fallback, the two switches.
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
  const { TrustScreen } = await import("./TrustScreen.tsx");
  const make = (p) =>
    createElement(TrustScreen, { vm: fromFixture("Autonomy"), ...props, ...p });
  const view = rtl.render(make({}));
  return { ...rtl, rerender: (p) => view.rerender(make(p)) };
}

const rowOf = (t, text) => t.screen.getByText(text).closest("tr");
const pressed = (el) => el.getAttribute("aria-pressed");

test("autonomy rows in board order", () => {
  assert.deepEqual(
    fromFixture("Autonomy").rows.map((r) => r.key),
    [
      "daily_list_send",
      "preview_send",
      "posts_schedule",
      "review_reply",
      "small_change",
      "address_buy",
      "refund_small",
      "entrepreneur_accept",
    ],
  );
});

test("week tiles as drawn", () => {
  assert.deepEqual(fromFixture("Autonomy").week, {
    approvals: 61,
    changedByYou: 3,
    changedPercent: 5,
    readyToTrust: 3,
    minutesPerDay: 25,
  });
});

test("always with you list", () => {
  assert.equal(fromFixture("Autonomy").alwaysWithAdmin.length, 5);
});

test("each row shows its own mode as the pressed pill", async () => {
  const t = await show();
  const vm = fromFixture("Autonomy");
  const labels = {
    ask: "Ask every time",
    spot_check: "Spot check",
    trusted: "Trusted",
  };
  for (const row of vm.rows) {
    const tr = rowOf(t, row.label);
    for (const [mode, label] of Object.entries(labels)) {
      const pill = t.within(tr).getByRole("button", { name: label });
      assert.equal(
        pressed(pill),
        String(row.mode === mode),
        `${row.key} ${mode}`,
      );
    }
  }
});

test("a different pill asks for that mode with the row's key; the pressed one asks for nothing", async () => {
  const calls = [];
  const t = await show({ onMode: (key, mode) => calls.push([key, mode]) });
  const tr = rowOf(t, "Sending a preview to an owner");
  t.fireEvent.click(t.within(tr).getByRole("button", { name: "Spot check" }));
  assert.deepEqual(calls, [], "the pressed pill is not a change");
  t.fireEvent.click(t.within(tr).getByRole("button", { name: "Trusted" }));
  assert.deepEqual(calls, [["preview_send", "trusted"]]);
});

test("a row follows the view model, never its own click", async () => {
  const t = await show({ onMode: () => {} });
  const tr = () => rowOf(t, "Scheduling a week of posts");
  t.fireEvent.click(t.within(tr()).getByRole("button", { name: "Trusted" }));
  assert.equal(
    pressed(t.within(tr()).getByRole("button", { name: "Trusted" })),
    "false",
  );
  const vm = fromFixture("Autonomy");
  vm.rows.find((r) => r.key === "posts_schedule").mode = "trusted";
  t.rerender({ vm });
  assert.equal(
    pressed(t.within(tr()).getByRole("button", { name: "Trusted" })),
    "true",
  );
  assert.equal(
    pressed(t.within(tr()).getByRole("button", { name: "Ask every time" })),
    "false",
  );
});

test("ready rows say so, other rows keep their own line", async () => {
  const t = await show();
  assert.ok(
    t
      .within(rowOf(t, "Sending the daily list of offers"))
      .getByText("Ready to trust"),
  );
  assert.ok(
    t
      .within(rowOf(t, "Buying a website address"))
      .getByText("From the prepaid balance"),
  );
  assert.equal(
    t
      .within(rowOf(t, "Scheduling a week of posts"))
      .queryByText("Ready to trust"),
    null,
  );
});

test("the fallback offers only Ask every time and Spot check, and reports a change", async () => {
  const calls = [];
  const t = await show({ onWithdrawTo: (mode) => calls.push(mode) });
  const card = t.screen
    .getByText("Trust is taken back when")
    .closest("section");
  const within = t.within(card);
  assert.equal(within.queryByRole("button", { name: "Trusted" }), null);
  t.fireEvent.click(within.getByRole("button", { name: "Ask every time" }));
  assert.deepEqual(calls, [], "the open fallback is not a change");
  t.fireEvent.click(within.getByRole("button", { name: "Spot check" }));
  assert.deepEqual(calls, ["spot_check"]);
});

test("the two switches report which one and the value they ask for", async () => {
  const calls = [];
  const t = await show({
    onWithdrawOn: (which, on) => calls.push([which, on]),
  });
  const changed = t.screen.getByRole("switch", {
    name: "You change or undo something it did",
  });
  const complaint = t.screen.getByRole("switch", {
    name: "A client or owner complains",
  });
  assert.equal(changed.getAttribute("aria-checked"), "true");
  t.fireEvent.click(changed);
  t.fireEvent.click(complaint);
  assert.deepEqual(calls, [
    ["changed", false],
    ["complaint", false],
  ]);
  assert.equal(
    changed.getAttribute("aria-checked"),
    "true",
    "they move only when the view model says so",
  );
  const vm = fromFixture("Autonomy");
  vm.withdrawOn.changed = false;
  t.rerender({ vm });
  assert.equal(
    t.screen
      .getByRole("switch", { name: "You change or undo something it did" })
      .getAttribute("aria-checked"),
    "false",
  );
});

test("each row's pills are a group named for that row, and the rows are headed by what they decide", async () => {
  const t = await show();
  const vm = fromFixture("Autonomy");
  for (const row of vm.rows) {
    const group = t.screen.getByRole("group", {
      name: `How much it asks: ${row.label}`,
    });
    assert.equal(t.within(group).getAllByRole("button").length, 3, row.key);
  }
  const table = t.screen.getByRole("table");
  assert.deepEqual(
    t
      .within(table)
      .getAllByRole("rowheader")
      .map((h) => h.textContent.includes(vm.rows[0].label))
      .slice(0, 1),
    [true],
  );
});

test("the fallback pills are a group named by the words beside them", async () => {
  const t = await show();
  const group = t.screen.getByRole("group", { name: "It goes back to" });
  assert.deepEqual(
    t
      .within(group)
      .getAllByRole("button")
      .map((b) => b.textContent),
    ["Ask every time", "Spot check"],
  );
});
