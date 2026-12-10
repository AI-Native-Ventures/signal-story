// P4-T11: the Clients list. The figures and rows as the board draws them, money left empty for an admin who may not see it,
// and every interaction: chips, search, the three drop-downs, the pager with its cursors, the client link and Export.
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
  "../../../../ui-refs/fixtures/admin",
);
const fixture = () =>
  JSON.parse(readFileSync(path.join(fixtures, "Clients.json"), "utf8"));

async function show(props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { ClientsScreen } = await import("./Clients.tsx");
  const make = (p) =>
    createElement(ClientsScreen, { vm: fixture(), ...props, ...p });
  const view = rtl.render(make({}));
  return { ...rtl, rerender: (p) => view.rerender(make(p)) };
}

const cells = (row) =>
  [...row.querySelectorAll("th, td")].map((c) => c.textContent.trim());

test("tabs: the six chips with their counts, All open, and the pager line", async () => {
  const t = await show();
  const group = t.screen.getByRole("group", { name: "Show clients" });
  const chips = t.within(group).getAllByRole("button");
  assert.deepEqual(
    chips.map((c) => c.textContent),
    [
      "All42",
      "R500 plan38",
      "R1,500 plan4",
      "Has an add-on5",
      "Payment problem3",
      "Cancelling1",
    ],
  );
  assert.deepEqual(
    chips.map((c) => c.getAttribute("aria-pressed")),
    ["true", "false", "false", "false", "false", "false"],
  );
  assert.ok(document.body.textContent.includes("1 to 8 of 42"));
});

test("rows: the first row and the payment column as drawn", async () => {
  const t = await show();
  const table = t.screen.getByRole("table", { name: "Clients" });
  const rows = [...table.querySelectorAll("tbody tr")];
  assert.equal(rows.length, 8);
  assert.deepEqual(cells(rows[0]), [
    "Nomsa BeautyBeauty salon, Soweto",
    "R1,500",
    "A person for support",
    "R2,000",
    "Paid",
    "Sat 5 Dec",
    "Thabo M.",
  ]);
  assert.deepEqual(
    rows.map((row) => cells(row)[4]),
    [
      "Paid",
      "Paid",
      "Failed twice",
      "Paid",
      "Paid",
      "Paid",
      "Due tomorrow",
      "Cancelling",
    ],
  );
  // The other columns of two more rows: a source word and an add-on, and an empty add-ons cell.
  assert.deepEqual(cells(rows[2]).slice(1, 4), ["R500", "Google care", "R800"]);
  assert.deepEqual(cells(rows[3]).slice(1, 4), ["R500", "", "R500"]);
  assert.equal(cells(rows[3])[6], "Friend of a client");
  assert.equal(cells(rows[1])[6], "Offer");
  assert.equal(cells(rows[4])[6], "Website");
});

test("badges use the board colour pairs", async () => {
  const t = await show();
  const tone = (word) =>
    t.screen
      .getAllByText(word)
      .find((el) => el.classList.contains("ss-badge"))
      .getAttribute("data-tone");
  assert.equal(tone("Paid"), "success");
  assert.equal(tone("Failed twice"), "danger");
  assert.equal(tone("Due tomorrow"), "neutral");
  assert.equal(tone("Cancelling"), "attention");
});

test("the payment words come from the enum: failed once and many times, paused, taken down", async () => {
  const vm = fixture();
  vm.rows[0].payment = { state: "failed", failures: 1 };
  vm.rows[1].payment = { state: "failed", failures: 3 };
  vm.rows[2].payment = { state: "paused" };
  vm.rows[3].payment = { state: "takenDown" };
  const t = await show({ vm });
  const rows = [...document.querySelectorAll("tbody tr")];
  assert.deepEqual(
    rows.slice(0, 4).map((row) => cells(row)[4]),
    ["Failed once", "Failed 3 times", "Paused", "Taken down"],
  );
  assert.ok(t.screen.getByText("Taken down").getAttribute("data-tone"));
});

test("a run-the-day admin sees the money cells empty: plan and pays", async () => {
  const vm = fixture();
  for (const row of vm.rows) {
    row.planCents = null;
    row.paysCents = null;
  }
  await show({ vm });
  const rows = [...document.querySelectorAll("tbody tr")];
  for (const row of rows) {
    const c = cells(row);
    assert.equal(c[1], "", "plan");
    assert.equal(c[3], "", "pays");
  }
  // No amount anywhere in the table (the "R500 plan" chip is a filter word, not a figure).
  const table = document.querySelector("table").textContent;
  assert.doesNotMatch(table, /R\d/);
});

test("a chip other than the open one reports its id, the open one reports nothing", async () => {
  const log = [];
  const t = await show({ onFilter: (id) => log.push(id) });
  const chip = (name) => t.screen.getByRole("button", { name });
  t.fireEvent.click(chip(/^Payment problem/));
  t.fireEvent.click(chip(/^R1,500 plan/));
  t.fireEvent.click(chip(/^All/));
  assert.deepEqual(log, ["paymentProblem", "plan1500"]);
});

test("search: what is typed is shown and reported, and a new model text replaces it", async () => {
  const log = [];
  const t = await show({ onSearch: (text) => log.push(text) });
  const box = t.screen.getByRole("searchbox", { name: "Search clients" });
  assert.equal(box.getAttribute("placeholder"), "Client name or number");
  t.fireEvent.change(box, { target: { value: "nom" } });
  assert.deepEqual(log, ["nom"]);
  assert.equal(box.value, "nom");
  t.rerender({ vm: { ...fixture(), search: "bakery" } });
  assert.equal(
    t.screen.getByRole("searchbox", { name: "Search clients" }).value,
    "bakery",
  );
});

test("the three drop-downs report which was pressed, and show a chosen value", async () => {
  const log = [];
  const vm = fixture();
  vm.filters = { area: "Soweto" };
  const t = await show({ vm, onOpenDropdown: (d) => log.push(d) });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Trade" }));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Soweto" }));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Brought in by" }));
  assert.deepEqual(log, ["trade", "area", "broughtIn"]);
  assert.equal(t.screen.queryByRole("button", { name: "Area" }), null);
});

test("pager: Next reports its direction and the model's cursor, Previous is off on the first page", async () => {
  const log = [];
  const t = await show({ onPage: (d, cursor) => log.push([d, cursor]) });
  const previous = t.screen.getByRole("button", { name: "Previous" });
  const next = t.screen.getByRole("button", { name: "Next" });
  assert.equal(previous.getAttribute("aria-disabled"), "true");
  t.fireEvent.click(previous);
  t.fireEvent.click(next);
  assert.deepEqual(log, [["next", "after:elegant-touch-upholstery"]]);

  const vm = fixture();
  vm.page = {
    from: 9,
    to: 16,
    total: 42,
    hasPrevious: true,
    hasNext: false,
    previousCursor: "before:nomsa-beauty",
    nextCursor: null,
  };
  t.rerender({ vm, onPage: (d, cursor) => log.push([d, cursor]) });
  assert.ok(document.body.textContent.includes("9 to 16 of 42"));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Previous" }));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Next" }));
  assert.deepEqual(log.at(-1), ["previous", "before:nomsa-beauty"]);
  assert.equal(log.length, 2);
});

test("a client's name reports its id on a plain click, and a Cmd click is left to the browser", async () => {
  const log = [];
  const t = await show({ onOpen: (id) => log.push(id) });
  const link = t.screen.getByRole("link", { name: /^Sbu's Car Wash/ });
  assert.equal(link.getAttribute("href"), "#client/sbus-car-wash");
  t.fireEvent.click(link, { metaKey: true });
  assert.deepEqual(log, []);
  t.fireEvent.click(link);
  assert.deepEqual(log, ["sbus-car-wash"]);
});

test("Export sends once while it is running, and is free again when it is done", async () => {
  let calls = 0;
  let finish = () => {};
  const t = await show({
    onExport: () => {
      calls += 1;
      return new Promise((resolve) => {
        finish = resolve;
      });
    },
  });
  const button = t.screen.getByRole("button", { name: "Export" });
  t.fireEvent.click(button);
  t.fireEvent.click(button);
  assert.equal(calls, 1);
  assert.equal(button.getAttribute("aria-busy"), "true");
  await t.act(async () => finish());
  assert.equal(button.getAttribute("aria-busy"), null);
  t.fireEvent.click(button);
  assert.equal(calls, 2);
});
