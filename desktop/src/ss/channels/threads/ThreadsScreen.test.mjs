// P6-T04: the Threads waiting for you screen. The look is checked by the board pixel check
// (pnpm -C desktop test:screens --grep Threads); this is what the VM promises and what a person does.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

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

test("row actions as drawn: three approvals and one call", () => {
  assert.deepEqual(
    fromFixture().rows.map((r) => r.action),
    ["approve", "approve", "approve", "call"],
  );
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

test("Approve is a chip, not a control: Open is the only control on a row", async () => {
  const t = await show({ vm: fromFixture() });
  const table = t.screen.getByRole("table", { name: "Threads" });
  const rows = [...table.querySelectorAll("tbody tr")];
  assert.equal(rows.length, 4);
  // Nothing on the page is a button named Approve or Needs a call, and the chips sit outside every link and button.
  assert.equal(t.screen.queryByRole("button", { name: /Approve/ }), null);
  assert.equal(t.screen.queryByRole("link", { name: /Approve/ }), null);
  assert.deepEqual(
    rows.map((r) => r.cells[4].textContent),
    ["Approve or look", "Approve", "Approve", "Needs a call"],
  );
  for (const row of rows) {
    assert.equal(
      row.cells[4].querySelectorAll("a, button, [tabindex]").length,
      0,
      "the chip is not focusable",
    );
    assert.deepEqual(
      [...row.querySelectorAll("a, button")].map((el) => el.tagName),
      ["A"],
      "one control on the row, and it is a link",
    );
  }
  assert.deepEqual(
    rows.map((r) => r.cells[1].textContent.replace(/\s+/g, " ").trim()),
    ["# previews", "# outreach", "# posts", "# going-live"],
  );
});

test("each Open is a link to its thread with its own name; a plain click asks the parent, a Cmd click does not", async () => {
  const opened = [];
  const t = await show({
    vm: fromFixture(),
    onOpen: (id) => void opened.push(id),
  });
  const names = fromFixture().rows.map((r) => `Open ${r.title}`);
  const links = t.screen.getAllByRole("link", { name: /^Open / });
  assert.deepEqual(
    links.map(
      (a) =>
        a.getAttribute("aria-label") ??
        a.textContent.replace(/\s+/g, " ").trim(),
    ),
    names,
  );
  assert.equal(new Set(names).size, 4, "the four names differ");
  assert.deepEqual(
    links.map((a) => a.getAttribute("href")),
    [
      "#thread/zodwa-preview",
      "#thread/tomorrow-list",
      "#thread/posts-next-week",
      "#thread/khaya-address",
    ],
  );
  // The words the eye sees are only "Open"; the thread's name is for screen readers.
  assert.equal(
    links[0].querySelector("span span").textContent.trim(),
    "Zodwa Hair Studio preview",
  );
  const plain = t.fireEvent.click(
    t.screen.getByRole("link", { name: "Open Khaya Locksmith address" }),
  );
  assert.equal(plain, false, "a plain click is handled, not followed");
  assert.deepEqual(opened, ["khaya-address"]);
  const modified = t.fireEvent.click(
    t.screen.getByRole("link", { name: "Open Zodwa Hair Studio preview" }),
    { metaKey: true },
  );
  assert.equal(
    modified,
    true,
    "a Cmd click is left to the browser (a new tab)",
  );
  assert.deepEqual(opened, ["khaya-address"]);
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
  assert.equal(t.screen.queryByRole("button", { name: /Show more/ }), null);
  t.rerender({
    vm: { ...fromFixture(), next: "cursor-2" },
    onMore: (c) => void more.push(c),
  });
  // The drawn words are "Show more"; the name a screen reader gets says what it shows more of.
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Show more threads" }),
  );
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
