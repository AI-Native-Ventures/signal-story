// P4-T13: Setup, Going live. The four figures, the chips, the rows with their step badges, and every interaction: the tab strip,
// the chips and the row buttons (Open, Nudge, Help him), each of which sends once while it is running.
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
  JSON.parse(readFileSync(path.join(fixtures, "Setup.json"), "utf8"));

async function show(props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { SetupGoingLiveScreen } = await import("./SetupGoingLive.tsx");
  const make = (p) =>
    createElement(SetupGoingLiveScreen, { vm: fixture(), ...props, ...p });
  const view = rtl.render(make({}));
  return { ...rtl, rerender: (p) => view.rerender(make(p)) };
}

const rowsOf = () =>
  [...document.querySelectorAll("tbody tr")].map((row) =>
    [...row.children].map((c) => c.textContent.trim()),
  );

test("going_live: the four figures, Stuck naming Khaya Locksmith and 8 days", async () => {
  await show();
  const tiles = [...document.querySelectorAll("dl.ss-stat-tile")].map((dl) =>
    [...dl.children].map((c) => c.textContent),
  );
  assert.deepEqual(tiles, [
    ["Going live", "2", "Paid, not live yet"],
    ["Addresses to connect", "3"],
    ["Stuck", "1", "Khaya Locksmith, 8 days"],
    ["Renewals in 30 days", "4"],
  ]);
});

test("the Stuck line is not drawn when nothing is stuck", async () => {
  const vm = fixture();
  vm.tiles.stuck = { count: 0 };
  await show({ vm });
  assert.ok(!document.body.textContent.includes("Khaya Locksmith, "));
});

test("the Stuck line needs both the business and how long: with only one of them it is not drawn", async () => {
  for (const stuck of [
    { count: 1, ageSeconds: 691200 },
    { count: 1, business: "Khaya Locksmith" },
  ]) {
    const vm = fixture();
    vm.tiles.stuck = stuck;
    const t = await show({ vm });
    const tile = [...document.querySelectorAll("dl.ss-stat-tile")][2];
    assert.equal(tile.children.length, 2, JSON.stringify(stuck));
    assert.ok(!document.body.textContent.includes("undefined"));
    t.cleanup();
  }
});

test("tabs: To do 5, Live 37, Renewals 4, To do open", async () => {
  const t = await show();
  const group = t.screen.getByRole("group", { name: "Show clients" });
  const chips = t.within(group).getAllByRole("button");
  assert.deepEqual(
    chips.map((c) => c.textContent),
    ["To do5", "Live37", "Renewals4"],
  );
  assert.deepEqual(
    chips.map((c) => c.getAttribute("aria-pressed")),
    ["true", "false", "false"],
  );
});

test("going_live_rows: Jabu's Tyres first, Khaya Locksmith with Help him, the last row Nudge", async () => {
  const t = await show();
  const rows = rowsOf();
  assert.equal(rows.length, 5);
  assert.deepEqual(rows[0], [
    "JTJabu's Tyres",
    "jabustyres.co.za",
    "New, we buy it",
    "Buying the address",
    "Paid today",
    "Open Jabu's Tyres",
  ]);
  assert.deepEqual(rows[2], [
    "KLKhaya Locksmith",
    "khayalocks.co.za",
    "He has one",
    "Cannot log in to the old one",
    "8 days",
    "Help him Khaya Locksmith",
  ]);
  assert.deepEqual(rows[4].slice(2, 6), [
    "They have one",
    "Waiting for their login",
    "2 days",
    "Nudge Royal Funeral Services",
  ]);
  const tone = (word) => t.screen.getByText(word).getAttribute("data-tone");
  assert.equal(tone("Buying the address"), "info");
  assert.equal(tone("Pointing to the website"), "info");
  assert.equal(tone("Checks before live"), "info");
  assert.equal(tone("Cannot log in to the old one"), "danger");
  assert.equal(tone("Waiting for their login"), "attention");
});

test("a chip other than the open one reports, the open one does not", async () => {
  const log = [];
  const t = await show({ onFilter: (tab) => log.push(tab) });
  const group = t.within(t.screen.getByRole("group", { name: "Show clients" }));
  t.fireEvent.click(group.getByRole("button", { name: /^Live/ }));
  t.fireEvent.click(group.getByRole("button", { name: /^Renewals/ }));
  t.fireEvent.click(group.getByRole("button", { name: /^To do/ }));
  assert.deepEqual(log, ["live", "renewals"]);
});

test("the tab strip: Going live is current, the others report, the open one does not", async () => {
  const log = [];
  const t = await show({ onTab: (tab) => log.push(tab) });
  const strip = t.within(
    t.screen.getByRole("navigation", { name: "Setup sections" }),
  );
  assert.equal(
    strip
      .getByRole("link", { name: "Going live" })
      .getAttribute("aria-current"),
    "page",
  );
  t.fireEvent.click(strip.getByRole("link", { name: "Add-ons" }));
  t.fireEvent.click(strip.getByRole("link", { name: "Client accounts" }));
  t.fireEvent.click(strip.getByRole("link", { name: "Going live" }));
  assert.deepEqual(log, ["addOns", "accounts"]);
});

test("each row button reports its own row to its own handler: Open, Help him, Nudge", async () => {
  const log = [];
  const t = await show({
    onOpen: (id) => log.push(["open", id]),
    onNudge: (id) => log.push(["nudge", id]),
    onHelp: (id) => log.push(["help", id]),
  });
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Open Nomsa Beauty" }),
  );
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Help him Khaya Locksmith" }),
  );
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Nudge Royal Funeral Services" }),
  );
  assert.deepEqual(log, [
    ["open", "s-nomsa-beauty"],
    ["help", "s-khaya-locksmith"],
    ["nudge", "s-royal-funeral"],
  ]);
});

test("a double tap on Nudge sends once, and the button is free again when it is done", async () => {
  const log = [];
  let finish = () => {};
  const t = await show({
    onNudge: (id) => {
      log.push(id);
      return new Promise((resolve) => {
        finish = resolve;
      });
    },
  });
  const nudge = t.screen.getByRole("button", {
    name: "Nudge Royal Funeral Services",
  });
  t.fireEvent.click(nudge);
  t.fireEvent.click(nudge);
  assert.deepEqual(log, ["s-royal-funeral"]);
  assert.equal(nudge.getAttribute("aria-busy"), "true");
  await t.act(async () => finish());
  assert.equal(nudge.getAttribute("aria-busy"), null);
  t.fireEvent.click(nudge);
  assert.equal(log.length, 2);
});

test("when Help him fails the row says so", async () => {
  const original = console.error;
  console.error = () => {};
  try {
    const t = await show({ onHelp: () => Promise.reject(new Error("no")) });
    await t.act(async () =>
      t.fireEvent.click(
        t.screen.getByRole("button", { name: "Help him Khaya Locksmith" }),
      ),
    );
    assert.equal(
      t.screen.getByRole("alert").textContent,
      "That did not work. Try again.",
    );
  } finally {
    console.error = original;
  }
});

test("rows follow the model: a new row list replaces the old one", async () => {
  const t = await show();
  const vm = fixture();
  vm.rows = vm.rows.slice(0, 2);
  t.rerender({ vm });
  assert.equal(rowsOf().length, 2);
});
