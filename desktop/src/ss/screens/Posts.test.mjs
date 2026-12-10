// P4-T14: the Posts screen. The look is checked by the board pixel check (pnpm -C desktop test:screens --grep admin/Posts);
// this is what the screen promises and what a person does with it.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";
import { rowAction } from "./Posts.vm.ts";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});
const fixture = JSON.parse(
  readFileSync(
    fileURLToPath(
      new URL("../../../../ui-refs/fixtures/admin/Posts.json", import.meta.url),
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
  const { PostsScreen } = await import("./Posts.tsx");
  const view = rtl.render(createElement(PostsScreen, props));
  const rerender = (next) => view.rerender(createElement(PostsScreen, next));
  return { ...rtl, container: view.container, rerender };
}

const rowTexts = (container) =>
  [...container.querySelectorAll("tbody tr")].map((tr) =>
    [...tr.children].map((cell) => cell.textContent),
  );

test("posts_tiles_tabs: the four numbers, the four tabs with their counts, and the two buttons", async () => {
  const t = await show({ vm: fromFixture() });
  const tiles = [...t.container.querySelectorAll("dl")].map((dl) => [
    dl.querySelector("dt").textContent,
    dl.querySelector("dd").textContent,
  ]);
  assert.deepEqual(tiles, [
    ["Made this week", "126"],
    ["For us to post", "15"],
    ["Posted so far", "9"],
    ["Waiting for a client's OK", "3"],
  ]);
  const tabs = t.screen
    .getAllByRole("button")
    .filter((b) => b.hasAttribute("aria-pressed"))
    .map((b) => [b.textContent, b.getAttribute("aria-pressed")]);
  assert.deepEqual(tabs, [
    ["For us to post6", "true"],
    ["Waiting for OK3", "false"],
    ["Posted9", "false"],
    ["Clients post these111", "false"],
  ]);
  assert.ok(t.screen.getByRole("link", { name: "Today's posting queue" }));
  assert.ok(t.screen.getByRole("button", { name: "Make next week's posts" }));
});

test("posts_rows: the first row, the statuses in order and the last action", async () => {
  const t = await show({ vm: fromFixture() });
  const rows = rowTexts(t.container);
  assert.deepEqual(rows[0].slice(0, 5), [
    "Sbu's Car Wash",
    "Before and afterA bakkie we did on Saturday",
    "Today 12:00",
    "Facebook, Instagram",
    "Due now",
  ]);
  assert.deepEqual(
    rows.map((r) => r[4]),
    [
      "Due now",
      "Due now",
      "Later today",
      "Later today",
      "Client said OK",
      "Waiting for OK",
    ],
  );
  assert.deepEqual(
    rows.map((r) => r[2]),
    [
      "Today 12:00",
      "Today 12:00",
      "Today 15:00",
      "Today 17:00",
      "Tomorrow 10:00",
      "Friday 10:00",
    ],
  );
  assert.match(rows[0][5], /^Mark as posted/);
  assert.match(rows[5][5], /^Open/);
});

test("which rows are marked by hand and which are only opened", () => {
  assert.equal(rowAction("due_now"), "mark_posted");
  assert.equal(rowAction("later_today"), "mark_posted");
  for (const status of [
    "client_said_ok",
    "waiting_for_ok",
    "posted",
    "clients_post",
  ]) {
    assert.equal(rowAction(status), "open", status);
  }
});

test("Mark as posted reports that row's id once, even when pressed twice before it finishes", async () => {
  const marked = [];
  let finish;
  const t = await show({
    vm: fromFixture(),
    onMarkPosted: (id) => {
      marked.push(id);
      return new Promise((resolve) => {
        finish = resolve;
      });
    },
  });
  const buttons = t.screen.getAllByRole("button", { name: /^Mark as posted/ });
  assert.equal(buttons.length, 4);
  assert.ok(
    t.screen.getByRole("button", {
      name: "Mark as posted Nomsa Beauty, December specials",
    }),
    "each button is named for its row",
  );
  t.fireEvent.click(buttons[1]);
  t.fireEvent.click(buttons[1]);
  assert.deepEqual(marked, ["post-2"]);
  await t.act(async () => finish());
  t.fireEvent.click(buttons[2]);
  assert.deepEqual(marked, ["post-2", "post-3"]);
});

test("a Mark as posted that fails says so under the button and can be tried again", async () => {
  const origError = console.error;
  console.error = () => {};
  try {
    let calls = 0;
    const t = await show({
      vm: fromFixture(),
      onMarkPosted: async () => {
        calls += 1;
        throw new Error("no");
      },
    });
    const first = t.screen.getAllByRole("button", {
      name: /^Mark as posted/,
    })[0];
    await t.act(async () => t.fireEvent.click(first));
    assert.equal(
      (await t.screen.findByRole("alert")).textContent,
      "Could not mark it as posted. Try again.",
    );
    await t.act(async () => t.fireEvent.click(first));
    assert.equal(calls, 2);
  } finally {
    console.error = origError;
  }
});

test("Make next week's posts runs once per press and says when it failed", async () => {
  const origError = console.error;
  console.error = () => {};
  try {
    let calls = 0;
    const t = await show({
      vm: fromFixture(),
      onMakeWeek: async () => {
        calls += 1;
        throw new Error("no");
      },
    });
    await t.act(async () =>
      t.fireEvent.click(
        t.screen.getByRole("button", { name: "Make next week's posts" }),
      ),
    );
    assert.equal(calls, 1);
    assert.equal(
      (await t.screen.findByRole("alert")).textContent,
      "The posts were not made. Try again.",
    );
  } finally {
    console.error = origError;
  }
});

test("a tab reports itself; the tab already on does not report", async () => {
  const tabs = [];
  const t = await show({ vm: fromFixture(), onTab: (tab) => tabs.push(tab) });
  t.fireEvent.click(t.screen.getByRole("button", { name: /^Waiting for OK/ }));
  t.fireEvent.click(
    t.screen.getByRole("button", { name: /^Clients post these/ }),
  );
  t.fireEvent.click(t.screen.getByRole("button", { name: /^For us to post/ }));
  assert.deepEqual(tabs, ["waiting_for_ok", "clients_post"]);
});

test("the tab on screen follows the view model, never a copy of it", async () => {
  const t = await show({ vm: fromFixture() });
  const next = { ...fromFixture(), tab: "posted" };
  t.rerender({ vm: next });
  const on = t.screen
    .getAllByRole("button")
    .filter((b) => b.getAttribute("aria-pressed") === "true");
  assert.deepEqual(
    on.map((b) => b.textContent),
    ["Posted9"],
  );
});

test("Open is a link that reports a plain click with its id and leaves a modified click to the browser", async () => {
  const opened = [];
  const t = await show({
    vm: fromFixture(),
    onOpen: (id) => opened.push(id),
  });
  const links = t.screen.getAllByRole("link", { name: /^Open/ });
  assert.equal(links.length, 2);
  assert.equal(links[0].getAttribute("href"), "#posts/post-5");
  t.fireEvent.click(links[0]);
  t.fireEvent.click(links[0], { ctrlKey: true });
  assert.deepEqual(opened, ["post-5"]);
});

test("Today's posting queue reports a plain click", async () => {
  let opened = 0;
  const t = await show({ vm: fromFixture(), onOpenQueue: () => (opened += 1) });
  t.fireEvent.click(
    t.screen.getByRole("link", { name: "Today's posting queue" }),
  );
  assert.equal(opened, 1);
});

test("the pager says where the page is and its buttons ask for the other pages", async () => {
  const calls = [];
  const vm = { ...fromFixture(), range: { from: 7, to: 12, total: 20 } };
  const t = await show({
    vm,
    onPrevious: () => calls.push("previous"),
    onNext: () => calls.push("next"),
  });
  assert.ok(t.screen.getByText("7 to 12 of 20"));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Previous" }));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Next" }));
  assert.deepEqual(calls, ["previous", "next"]);
});

test("a pager button with no page behind it is off and asks for nothing", async () => {
  const calls = [];
  const vm = { ...fromFixture(), hasPrevious: false, hasNext: false };
  const t = await show({
    vm,
    onPrevious: () => calls.push("previous"),
    onNext: () => calls.push("next"),
  });
  const previous = t.screen.getByRole("button", { name: "Previous" });
  t.fireEvent.click(previous);
  t.fireEvent.click(t.screen.getByRole("button", { name: "Next" }));
  assert.equal(previous.getAttribute("aria-disabled"), "true");
  assert.deepEqual(calls, []);
});
