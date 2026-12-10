// P4-T12: the Requests list. The four figures, the chips, the rows with who has each request and its age, the state badges,
// and every interaction: chips, the client drop-down, Open on a row and the pager.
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
  JSON.parse(readFileSync(path.join(fixtures, "Requests.json"), "utf8"));

async function show(props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { RequestsScreen } = await import("./Requests.tsx");
  const make = (p) =>
    createElement(RequestsScreen, { vm: fixture(), ...props, ...p });
  const view = rtl.render(make({}));
  return { ...rtl, rerender: (p) => view.rerender(make(p)) };
}

const rowsOf = () =>
  [...document.querySelectorAll("tbody tr")].map((row) =>
    [...row.children].map((c) => c.textContent.trim()),
  );

test("tiles: Open 9, Waiting for you 2 with Oldest: 1 day, Done by agents this week 31, Usual time to done 5 hours", async () => {
  await show();
  const tiles = [...document.querySelectorAll("dl.ss-stat-tile")].map((dl) =>
    [...dl.children].map((c) => c.textContent),
  );
  assert.deepEqual(tiles, [
    ["Open", "9"],
    ["Waiting for you", "2", "Oldest: 1 day"],
    ["Done by agents this week", "31"],
    ["Usual time to done", "5 hours"],
  ]);
});

test("the Oldest line is not drawn when nothing is waiting", async () => {
  const vm = fixture();
  vm.tiles.waitingForYou = 0;
  vm.tiles.oldestWaitingSeconds = null;
  await show({ vm });
  assert.ok(!document.body.textContent.includes("Oldest"));
});

test("tabs: All 9, Changes 4, Photos 2, Brand 1, Passed on from a chat 2, All open", async () => {
  const t = await show();
  const group = t.screen.getByRole("group", { name: "Show requests" });
  const chips = t.within(group).getAllByRole("button");
  assert.deepEqual(
    chips.map((c) => c.textContent),
    ["All9", "Changes4", "Photos2", "Brand1", "Passed on from a chat2"],
  );
  assert.deepEqual(
    chips.map((c) => c.getAttribute("aria-pressed")),
    ["true", "false", "false", "false", "false"],
  );
  assert.ok(document.body.textContent.includes("1 to 7 of 9"));
});

test("rows: the first row, the With column, the ages and the state badges as drawn", async () => {
  const t = await show();
  const rows = rowsOf();
  assert.equal(rows.length, 7);
  assert.deepEqual(rows[0], [
    "NBNomsa Beauty",
    "A page for her second branch",
    "Thabo M., in chat",
    "You",
    "3 hours",
    "Needs you",
    "Open Nomsa Beauty",
  ]);
  assert.deepEqual(
    rows.map((r) => r[3]),
    [
      "You",
      "Designer",
      "Lerato K.",
      "Publisher",
      "Designer",
      "Designer",
      "You",
    ],
  );
  assert.deepEqual(
    rows.map((r) => r[5]),
    [
      "Needs you",
      "Being done",
      "Answered",
      "Being done",
      "Being done",
      "Being done",
      "Needs you",
    ],
  );
  assert.deepEqual(
    rows.map((r) => r[2]),
    [
      "Thabo M., in chat",
      "Thabo M., after a call",
      "Talk to us",
      "Photos tab",
      "Brand",
      "Ask for a change",
      "Add more",
    ],
  );
  assert.deepEqual(
    rows.map((r) => r[4]),
    ["3 hours", "2 hours", "2 hours", "1 hour", "5 hours", "20 min", "1 day"],
  );
  const tone = (word, nth = 0) =>
    t.screen.getAllByText(word)[nth].getAttribute("data-tone");
  assert.equal(tone("Needs you"), "danger");
  assert.equal(tone("Being done"), "info");
  assert.equal(tone("Answered"), "info");
});

test("a chip other than the open one reports its id", async () => {
  const log = [];
  const t = await show({ onFilter: (id) => log.push(id) });
  const group = t.within(
    t.screen.getByRole("group", { name: "Show requests" }),
  );
  t.fireEvent.click(group.getByRole("button", { name: /^Passed on/ }));
  t.fireEvent.click(group.getByRole("button", { name: /^Photos/ }));
  t.fireEvent.click(group.getByRole("button", { name: /^All/ }));
  assert.deepEqual(log, ["passedOn", "photos"]);
});

test("the client drop-down reports, and shows a chosen client", async () => {
  let presses = 0;
  const t = await show({ onOpenClientFilter: () => (presses += 1) });
  t.fireEvent.click(t.screen.getByRole("button", { name: "All clients" }));
  assert.equal(presses, 1);
  t.rerender({ vm: { ...fixture(), client: "Corner Bakery" } });
  assert.equal(t.screen.queryByRole("button", { name: "All clients" }), null);
  assert.ok(t.screen.getByRole("button", { name: "Corner Bakery" }));
});

test("Open reports the row id, and a second press while it is still running sends nothing", async () => {
  const log = [];
  let finish = () => {};
  const t = await show({
    onOpen: (id) => {
      log.push(id);
      return new Promise((resolve) => {
        finish = resolve;
      });
    },
  });
  const open = t.screen.getByRole("button", { name: "Open Corner Bakery" });
  t.fireEvent.click(open);
  t.fireEvent.click(open);
  assert.deepEqual(log, ["r-corner-bakery-prices"]);
  await t.act(async () => finish());
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Open Jabu's Tyres" }),
  );
  assert.deepEqual(log, ["r-corner-bakery-prices", "r-jabu-hours"]);
});

test("pager: Next reports the cursor of the model, and Previous is off on the first page", async () => {
  const log = [];
  const t = await show({ onPage: (d, c) => log.push([d, c]) });
  const previous = t.screen.getByRole("button", { name: "Previous" });
  assert.equal(previous.getAttribute("aria-disabled"), "true");
  t.fireEvent.click(previous);
  t.fireEvent.click(t.screen.getByRole("button", { name: "Next" }));
  assert.deepEqual(log, [["next", "after:r-mama-thandi-menu"]]);
});

test("when Open fails the row says so and the button is free to press again", async () => {
  const log = [];
  const original = console.error;
  console.error = () => {};
  try {
    const t = await show({
      onOpen: (id) => {
        log.push(id);
        return Promise.reject(new Error("no"));
      },
    });
    const open = t.screen.getByRole("button", { name: "Open Corner Bakery" });
    await t.act(async () => t.fireEvent.click(open));
    assert.equal(
      t.screen.getByRole("alert").textContent,
      "That did not work. Try again.",
    );
    await t.act(async () => t.fireEvent.click(open));
    assert.equal(log.length, 2);
  } finally {
    console.error = original;
  }
});
