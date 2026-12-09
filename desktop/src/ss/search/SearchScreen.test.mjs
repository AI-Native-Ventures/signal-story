// P6-T50: global Search results. A search field, the count and the matches in groups (Clients, Leads, Messages).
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
const fromFixture = (name) =>
  JSON.parse(readFileSync(path.join(fixtures, `${name}.json`), "utf8"));

async function show(props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { SearchScreen } = await import("./SearchScreen.tsx");
  const make = (p) =>
    createElement(SearchScreen, { vm: fromFixture("Search"), ...props, ...p });
  const view = rtl.render(make({}));
  return { ...rtl, rerender: (p) => view.rerender(make(p)) };
}

test("results as drawn", () => {
  const vm = fromFixture("Search");
  assert.equal(vm.total, 4);
  assert.deepEqual(
    vm.groups.map((g) => g.title),
    ["Clients", "Leads", "Messages"],
  );
  assert.deepEqual(
    vm.groups.map((g) => g.rows.length),
    [1, 2, 1],
  );
  assert.partialDeepStrictEqual(vm.groups[0].rows[0], {
    title: "Corner Bakery",
    line: "Tembisa. Paid today. Thabo M.",
    chip: "Client",
  });
  assert.deepEqual(
    vm.groups[1].rows.map((r) => [r.title, r.chip]),
    [
      ["Sunrise Bakery", "Offer sent"],
      ["Bakers Corner", "Next to send"],
    ],
  );
  assert.partialDeepStrictEqual(vm.groups[2].rows[0], {
    title: "Corner Bakery",
    line: "Ma Dlamini: The cake prices are old.",
    chip: "Chat",
  });
});

test("total equals the sum of the rows, in the fixture and in the model builder", async () => {
  const vm = fromFixture("Search");
  assert.equal(
    vm.total,
    vm.groups.reduce((n, g) => n + g.rows.length, 0),
  );
  const { searchVm } = await import("./SearchScreen.vm.ts");
  const row = (id) => ({
    id,
    title: id,
    line: "",
    chip: "Chat",
    target: { kind: "thread", id },
  });
  const built = searchVm("x", [
    { kind: "clients", title: "Clients", rows: [] },
    { kind: "leads", title: "Leads", rows: [row("a"), row("b")] },
    { kind: "messages", title: "Messages", rows: [row("c")] },
  ]);
  assert.equal(built.total, 3);
  assert.deepEqual(
    built.groups.map((g) => g.title),
    ["Leads", "Messages"],
    "an empty group is dropped",
  );
});

test("a row click calls onOpen with its typed target once, and the link still has its href", async () => {
  const opened = [];
  const t = await show({ onOpen: (target) => opened.push(target) });
  const row = t.screen.getByRole("link", { name: /Sunrise Bakery/ });
  assert.ok(row.getAttribute("href"));
  const notStopped = t.fireEvent.click(row);
  assert.deepEqual(opened, [{ kind: "lead", id: "sunrise-bakery" }]);
  assert.equal(
    notStopped,
    false,
    "a plain click is handled in the app, not by the browser",
  );
  t.fireEvent.click(t.screen.getByRole("link", { name: /Ma Dlamini/ }));
  assert.deepEqual(opened[1], { kind: "thread", id: "corner-bakery" });
  assert.equal(opened.length, 2);
});

test("a modified click is left to the browser: no onOpen, the default is not prevented", async () => {
  const opened = [];
  const t = await show({ onOpen: (target) => opened.push(target) });
  const row = t.screen.getByRole("link", { name: /Bakers Corner/ });
  for (const mod of [
    { metaKey: true },
    { ctrlKey: true },
    { shiftKey: true },
  ]) {
    const notStopped = t.fireEvent.click(row, mod);
    assert.equal(notStopped, true);
  }
  assert.deepEqual(opened, []);
});

test("every row is a link with its own name, and the groups are lists", async () => {
  const t = await show();
  const area = t.within(t.screen.getByRole("search"));
  const links = area.getAllByRole("link");
  const names = links.map((l) => l.textContent);
  assert.equal(links.length, 4);
  assert.equal(new Set(names).size, 4, names.join(" | "));
  assert.equal(area.getAllByRole("list").length, 3);
  const leads = area.getByRole("list", { name: "Leads" });
  assert.equal(t.within(leads).getAllByRole("listitem").length, 2);
});

test("the field and the results are one search landmark, and the count is a polite status", async () => {
  const t = await show();
  const search = t.screen.getByRole("search", { name: "Search" });
  assert.ok(t.within(search).getByRole("searchbox", { name: "Search" }));
  assert.equal(t.within(search).getAllByRole("link").length, 4);
  const status = t.within(search).getByRole("status");
  assert.equal(status.textContent, "4 results");
  const vm = fromFixture("Search");
  vm.total = 1;
  vm.groups = vm.groups.slice(0, 1);
  t.rerender({ vm });
  assert.equal(t.screen.getByRole("status").textContent, "1 result");
});

test("typing tells the parent and shows what was typed; a new query from the model replaces it", async () => {
  const typed = [];
  const t = await show({ onQueryChange: (q) => typed.push(q) });
  const box = t.screen.getByRole("searchbox", { name: "Search" });
  assert.equal(box.value, "bakery");
  t.fireEvent.change(box, { target: { value: "bakers" } });
  assert.deepEqual(typed, ["bakers"]);
  assert.equal(box.value, "bakers");
  const vm = fromFixture("Search");
  vm.query = "corner";
  t.rerender({ vm });
  assert.equal(box.value, "corner");
  const same = fromFixture("Search");
  same.query = "corner";
  t.fireEvent.change(box, { target: { value: "corner b" } });
  t.rerender({ vm: same });
  assert.equal(box.value, "corner b", "an equal model does not undo typing");
});

test("a query with no results says so in one plain line, and an empty query says nothing", async () => {
  const none = { query: "zzz", total: 0, groups: [] };
  const t = await show({ vm: none });
  assert.ok(t.screen.getByText("Nothing found for this search."));
  assert.equal(t.screen.getByRole("status").textContent, "0 results");
  assert.equal(
    t.within(t.screen.getByRole("search")).queryAllByRole("link").length,
    0,
  );
  t.rerender({ vm: { query: "", total: 0, groups: [] } });
  assert.ok(!t.screen.queryByText("Nothing found for this search."));
  assert.equal(t.screen.getByRole("status").textContent, "");
});

test("typing does not draw the result rows again", async () => {
  let calls = 0;
  const hrefFor = (target) => {
    calls += 1;
    return `#${target.kind}-${target.id}`;
  };
  const t = await show({ hrefFor });
  const before = calls;
  assert.ok(before >= 4);
  const box = t.screen.getByRole("searchbox", { name: "Search" });
  for (const q of ["b", "ba", "bak", "bake"]) {
    t.fireEvent.change(box, { target: { value: q } });
  }
  assert.equal(calls, before, "the rows are made once for one result");
});

test("an empty group is not drawn even when the model keeps it", async () => {
  const vm = fromFixture("Search");
  vm.groups[1].rows = [];
  vm.total = 2;
  const t = await show({ vm });
  assert.ok(!t.screen.queryByRole("heading", { name: "Leads" }));
  assert.equal(
    t.within(t.screen.getByRole("search")).getAllByRole("link").length,
    2,
  );
});
