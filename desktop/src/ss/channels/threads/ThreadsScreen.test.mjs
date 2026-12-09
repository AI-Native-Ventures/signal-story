// P6-T04: the Threads waiting for you screen. The look is checked by the board pixel check
// (pnpm -C desktop test:screens --grep Threads); this is what the VM promises and what a person does.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";
import { buttonsFor } from "./ThreadsScreen.vm.ts";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});
const fixture = JSON.parse(
  readFileSync(
    fileURLToPath(
      new URL(
        "../../../../../ui-refs/fixtures/admin/Threads.json",
        import.meta.url,
      ),
    ),
    "utf8",
  ),
);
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
  const { ThreadsScreen } = await import("./ThreadsScreen.tsx");
  const view = rtl.render(createElement(ThreadsScreen, props));
  const rerender = (next) => view.rerender(createElement(ThreadsScreen, next));
  return { ...rtl, rerender };
}

test("tab counts as drawn", () => {
  assert.deepEqual(fromFixture().counts, {
    waiting: 4,
    following: 9,
    doneToday: 31,
  });
});

test("row actions", () => {
  const rows = fromFixture().rows;
  assert.deepEqual(
    rows.map((r) => r.action),
    ["approve", "approve", "approve", "call"],
  );
  assert.deepEqual(buttonsFor(rows[3]), ["Open"]); // 'Needs a call' is a chip, not a button
  assert.deepEqual(buttonsFor(rows[0]), ["Approve", "Open"]);
});

test("the tabs draw the three counts, in order, and the VM's tab is the pressed one", async () => {
  const t = await show({ vm: fromFixture() });
  const group = t.screen.getByRole("group", { name: "Show" });
  const chips = [...group.querySelectorAll("button")];
  assert.deepEqual(
    chips.map((b) => [
      b.firstChild.textContent,
      b.lastChild.textContent,
      b.getAttribute("aria-pressed"),
    ]),
    [
      ["Waiting for you", "4", "true"],
      ["You are following", "9", "false"],
      ["Done today", "31", "false"],
    ],
  );
  // The pressed tab follows the VM, not a click.
  t.rerender({ vm: { ...fromFixture(), tab: "done" } });
  const again = [
    ...t.screen.getByRole("group", { name: "Show" }).querySelectorAll("button"),
  ];
  assert.deepEqual(
    again.map((b) => b.getAttribute("aria-pressed")),
    ["false", "false", "true"],
  );
});

test("tab change asks the parent, does not fetch", async () => {
  const picked = [];
  const t = await show({
    vm: fromFixture(),
    onTab: (tab) => void picked.push(tab),
  });
  t.fireEvent.click(
    t.screen.getByRole("button", { name: /You are following/ }),
  );
  assert.deepEqual(picked, ["following"]);
  // The screen did not change tab on its own: the VM still says "waiting".
  assert.equal(
    t.screen
      .getByRole("button", { name: /Waiting for you/ })
      .getAttribute("aria-pressed"),
    "true",
  );
  t.fireEvent.click(t.screen.getByRole("button", { name: /Done today/ }));
  assert.deepEqual(picked, ["following", "done"]);
  // Pressing the tab that is already open asks for nothing.
  t.fireEvent.click(t.screen.getByRole("button", { name: /Waiting for you/ }));
  assert.deepEqual(picked, ["following", "done"]);
});

test("each row has one Open button, chips say what is needed, and the chip is not a button", async () => {
  const opened = [];
  const t = await show({
    vm: fromFixture(),
    onOpen: (id) => void opened.push(id),
  });
  const table = t.screen.getByRole("table", { name: "Threads" });
  const rows = [...table.querySelectorAll("tbody tr")];
  assert.equal(rows.length, 4);
  assert.deepEqual(
    rows.map((r) =>
      [...r.querySelectorAll("button")].map((b) => b.textContent),
    ),
    [["Open"], ["Open"], ["Open"], ["Open"]],
  );
  assert.deepEqual(
    rows.map((r) => r.cells[4].textContent),
    ["Approve or look", "Approve", "Approve", "Needs a call"],
  );
  assert.deepEqual(
    rows.map((r) => r.cells[1].textContent.replace(/\s+/g, " ").trim()),
    ["# previews", "# outreach", "# posts", "# going-live"],
  );
  t.fireEvent.click(rows[3].querySelector("button"));
  t.fireEvent.click(rows[0].querySelector("button"));
  assert.deepEqual(opened, ["khaya-address", "zodwa-preview"]);
});

test("rows follow the VM: a new tab's rows replace the old ones", async () => {
  const t = await show({ vm: fromFixture() });
  const next = {
    ...fromFixture(),
    tab: "following",
    rows: fromFixture().rows.slice(1, 2),
  };
  t.rerender({ vm: next });
  const rows = t.screen
    .getByRole("table", { name: "Threads" })
    .querySelectorAll("tbody tr");
  assert.equal(rows.length, 1);
  assert.match(rows[0].textContent, /Tomorrow's list of 30/);
});

test("Show more appears only with a cursor and hands the cursor back", async () => {
  const more = [];
  const t = await show({ vm: fromFixture(), onMore: (c) => void more.push(c) });
  assert.equal(t.screen.queryByRole("button", { name: "Show more" }), null);
  t.rerender({
    vm: { ...fromFixture(), next: "cursor-2" },
    onMore: (c) => void more.push(c),
  });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Show more" }));
  assert.deepEqual(more, ["cursor-2"]);
});

test("the side card names the three places and Back to channels is a link", async () => {
  const t = await show({ vm: fromFixture() });
  const heading = t.screen.getByRole("heading", {
    name: "One list, three places",
  });
  const text = heading.closest("section").textContent;
  for (const word of [
    "Needs a person",
    "Browser approvals",
    "Approve in any of them",
    "It clears in all three",
  ])
    assert.ok(text.includes(word), word);
  assert.equal(
    t.screen
      .getByRole("link", { name: "Back to channels" })
      .getAttribute("href"),
    "#channels",
  );
});
