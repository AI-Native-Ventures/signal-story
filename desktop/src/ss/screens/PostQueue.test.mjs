// P4-T14: the posting queue screen. The look is checked by the board pixel check
// (pnpm -C desktop test:screens --grep admin/PostQueue); this is what the screen promises and what a person does with it.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";
import { dueCount, queueAction } from "./PostQueue.vm.ts";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});
const fixture = JSON.parse(
  readFileSync(
    fileURLToPath(
      new URL(
        "../../../../ui-refs/fixtures/admin/PostQueue.json",
        import.meta.url,
      ),
    ),
    "utf8",
  ),
);
const fromFixture = (over = {}) => ({ ...structuredClone(fixture), ...over });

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
  const { PostQueueScreen } = await import("./PostQueue.tsx");
  const view = rtl.render(createElement(PostQueueScreen, props));
  const rerender = (next) =>
    view.rerender(createElement(PostQueueScreen, next));
  return { ...rtl, container: view.container, rerender };
}

const rowTexts = (container) =>
  [...container.querySelectorAll("tbody tr")].map((tr) =>
    [...tr.children].map((cell) => cell.textContent),
  );

test("queue: the day, the four tiles, the breadcrumb and the first row", async () => {
  const t = await show({ vm: fromFixture() });
  assert.ok(t.screen.getByRole("heading", { level: 1, name: "Posting queue" }));
  assert.ok(t.screen.getByRole("button", { name: "Day: Today, 8 December" }));
  assert.ok(t.screen.getByRole("button", { name: "Mark all posted" }));
  const crumb = t
    .within(t.screen.getByRole("navigation", { name: "Breadcrumb" }))
    .getByRole("link", { name: "Posts" });
  assert.equal(crumb.getAttribute("href"), "#posts");
  const tiles = [...t.container.querySelectorAll("dl")].map((dl) => [
    dl.querySelector("dt").textContent,
    dl.querySelector("dd").textContent,
  ]);
  assert.deepEqual(tiles, [
    ["To post today", "5"],
    ["Posted", "3"],
    ["Late", "0"],
    ["Clients we post for", "5"],
  ]);
  const rows = rowTexts(t.container);
  assert.deepEqual(rows[0].slice(0, 6), [
    "09:00",
    "SCSbu's Car Wash",
    "Full valet R120, this week only",
    "Both",
    "We have it",
    "Posted 09:02",
  ]);
  assert.match(rows[0][6], /^Open/);
});

test("queue: the 15:00 row is due with Post, and the Khaya Locksmith row says Instagram is missing", async () => {
  const t = await show({ vm: fromFixture() });
  const rows = rowTexts(t.container);
  assert.equal(rows[3][0], "15:00");
  assert.equal(rows[3][5], "Due");
  assert.match(rows[3][6], /^Post/);
  assert.equal(rows[4][1], "KLKhaya Locksmith");
  assert.equal(rows[4][4], "Instagram missing");
  assert.equal(rows[4][5], "Due");
  assert.match(rows[4][6], /^Post/);
});

test("Post shows only when the browser can post; otherwise a due row is marked posted by hand", async () => {
  assert.equal(queueAction({ state: "due" }, true), "post");
  assert.equal(queueAction({ state: "due" }, false), "mark_posted");
  assert.equal(queueAction({ state: "posted" }, true), "open");
  assert.equal(queueAction({ state: "posted" }, false), "open");
  const on = await show({ vm: fromFixture({ browserPosting: true }) });
  assert.equal(on.screen.getAllByRole("button", { name: /^Post / }).length, 2);
  assert.equal(
    on.screen.queryAllByRole("button", { name: /^Mark as posted/ }).length,
    0,
  );
  on.cleanup();
  const off = await show({ vm: fromFixture({ browserPosting: false }) });
  assert.equal(
    off.screen.queryAllByRole("button", { name: /^Post / }).length,
    0,
  );
  assert.equal(
    off.screen.getAllByRole("button", { name: /^Mark as posted/ }).length,
    2,
  );
});

test("Post reports that row's id once, even when pressed twice before it finishes", async () => {
  const posted = [];
  let finish;
  const t = await show({
    vm: fromFixture(),
    onPostNow: (id) => {
      posted.push(id);
      return new Promise((resolve) => {
        finish = resolve;
      });
    },
  });
  const button = t.screen.getByRole("button", {
    name: "Post Khaya Locksmith, Locked out? 30 minutes to you",
  });
  t.fireEvent.click(button);
  t.fireEvent.click(button);
  assert.deepEqual(posted, ["q-5"]);
  await t.act(async () => finish());
});

test("Mark as posted (no browser posting) reports that row's id", async () => {
  const marked = [];
  const t = await show({
    vm: fromFixture({ browserPosting: false }),
    onMarkPosted: (id) => marked.push(id),
  });
  const buttons = t.screen.getAllByRole("button", { name: /^Mark as posted/ });
  t.fireEvent.click(buttons[0]);
  assert.deepEqual(marked, ["q-4"]);
});

test("Mark all posted asks once per press and is off when nothing is due", async () => {
  let calls = 0;
  const t = await show({
    vm: fromFixture(),
    onMarkAllPosted: () => (calls += 1),
  });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Mark all posted" }));
  assert.equal(calls, 1);
  t.cleanup();

  const rows = fromFixture().rows.map((row) => ({
    ...row,
    state: "posted",
    postedAt: "09:00",
  }));
  assert.equal(dueCount(rows), 0);
  let again = 0;
  const done = await show({
    vm: fromFixture({ rows }),
    onMarkAllPosted: () => (again += 1),
  });
  const button = done.screen.getByRole("button", { name: "Mark all posted" });
  done.fireEvent.click(button);
  assert.equal(button.getAttribute("aria-disabled"), "true");
  assert.equal(again, 0);
});

test("a failed Mark all posted says so and the button can be pressed again", async () => {
  const origError = console.error;
  console.error = () => {};
  try {
    let calls = 0;
    const t = await show({
      vm: fromFixture(),
      onMarkAllPosted: async () => {
        calls += 1;
        throw new Error("no");
      },
    });
    const button = t.screen.getByRole("button", { name: "Mark all posted" });
    await t.act(async () => t.fireEvent.click(button));
    assert.equal(
      (await t.screen.findByRole("alert")).textContent,
      "Could not mark them all as posted. Try again.",
    );
    await t.act(async () => t.fireEvent.click(button));
    assert.equal(calls, 2);
  } finally {
    console.error = origError;
  }
});

test("the day button asks the parent to choose a day", async () => {
  let asked = 0;
  const t = await show({ vm: fromFixture(), onChooseDay: () => (asked += 1) });
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Day: Today, 8 December" }),
  );
  assert.equal(asked, 1);
});

test("Open on a posted row reports a plain click with the row's id and leaves a modified click to the browser", async () => {
  const opened = [];
  const t = await show({ vm: fromFixture(), onOpen: (id) => opened.push(id) });
  const links = t.screen.getAllByRole("link", { name: /^Open/ });
  assert.equal(links.length, 3);
  t.fireEvent.click(links[1]);
  t.fireEvent.click(links[1], { metaKey: true });
  assert.deepEqual(opened, ["q-2"]);
});
