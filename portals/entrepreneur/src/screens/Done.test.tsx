// entrepreneur/Done behaviour: each finished business shows how it ended, with the day in Johannesburg time, rows keep the
// server's order, and the tab count is the server's. Pixels and exact copy: `pnpm -C portals/entrepreneur test:screens --grep Done`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import { type DoneVm, dayLabel, doneVm } from "./Done.vm.ts";

const fixture: DoneVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/entrepreneur/Done.json",
    ),
    "utf8",
  ),
);

// Friday 11 December 2026, 10:00 in Johannesburg.
const NOW = Date.UTC(2026, 11, 11, 8, 0);
const DAY = 24 * 60 * 60 * 1000;

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

before(() => {
  Object.assign(globalThis, {
    document: dom.window.document,
    window: dom.window,
    HTMLElement: dom.window.HTMLElement,
    Node: dom.window.Node,
    IS_REACT_ACT_ENVIRONMENT: true,
  });
});

afterEach(async () => {
  const { cleanup } = await import("@testing-library/react");
  cleanup();
});

after(() => dom.window.close());

async function draw(vm: DoneVm) {
  const { createElement } = await import("react");
  const { render, within } = await import("@testing-library/react");
  const { DoneScreen } = await import("./Done.tsx");
  render(createElement(DoneScreen, { vm }));
  return { body: within(document.body) };
}

test("each row shows the business, the day and what happened, and a badge for how it ended", async () => {
  const { body } = await draw(fixture);
  assert.ok(body.getByText("Today. Paid 10 minutes ago."));
  assert.ok(body.getByText("Yesterday. Her prices are old."));
  for (const status of [
    "Paid",
    "Waiting to pay",
    "Wants a change",
    "No answer",
    "Not interested",
  ]) {
    assert.ok(body.getAllByText(status).length >= 1, status);
  }
  assert.equal(body.getAllByText("Paid").length, 2);
});

test("rows keep the server's order and the tab counts are the server's, not the six rows", async () => {
  const { body } = await draw(fixture);
  const names = [
    "Corner Bakery",
    "Kwa Mzi Tyres",
    "Jozi Glass",
    "Mfura Upholstery",
    "Sbu Spares",
    "Zodwa Catering",
  ];
  const found = body.getAllByText(
    /^(Corner Bakery|Kwa Mzi Tyres|Jozi Glass|Mfura Upholstery|Sbu Spares|Zodwa Catering)$/,
  );
  assert.deepEqual(
    found.map((el) => el.textContent),
    names,
  );
  assert.ok(body.getByRole("link", { name: /^Done\s*9$/ }));
  assert.equal(
    body.getByRole("link", { name: /^Done/ }).getAttribute("aria-current"),
    "page",
  );
});

test("dayLabel: today, yesterday, the weekday for the last six days, then Earlier", () => {
  assert.equal(dayLabel(NOW - 3_600_000, NOW), "Today");
  assert.equal(dayLabel(NOW - DAY, NOW), "Yesterday");
  assert.equal(dayLabel(NOW - 4 * DAY, NOW), "Monday");
  assert.equal(dayLabel(NOW - 7 * DAY, NOW), "Earlier");
});

test("dayLabel uses Johannesburg's midnight: 22:30 UTC the day before is already today", () => {
  const justAfterMidnight = Date.UTC(2026, 11, 11, 22, 30); // 00:30 on the 12th in Johannesburg
  assert.equal(
    dayLabel(Date.UTC(2026, 11, 11, 21, 0), justAfterMidnight),
    "Yesterday",
  );
  assert.equal(
    dayLabel(Date.UTC(2026, 11, 11, 22, 10), justAfterMidnight),
    "Today",
  );
});

test("doneVm builds the line, keeps the order and drops an outcome it does not know", () => {
  const vm = doneVm(
    { initials: "TM", unread: 0 },
    {
      counts: { to_call: 0, call_backs: 0, done: 3 },
      done: [
        {
          id: "a",
          business: "A",
          at: NOW - 600_000,
          detail: "Paid 10 minutes ago.",
          outcome: "paid",
        },
        { id: "z", business: "Z", at: NOW, detail: "?", outcome: "mystery" },
        {
          id: "b",
          business: "B",
          at: NOW - DAY,
          detail: "Try 2 of 3.",
          outcome: "no_answer",
        },
      ],
    },
    NOW,
  );
  assert.deepEqual(
    vm.rows.map((r) => [r.id, r.line, r.outcome]),
    [
      ["a", "Today. Paid 10 minutes ago.", "paid"],
      ["b", "Yesterday. Try 2 of 3.", "no_answer"],
    ],
  );
  assert.equal(vm.chrome.counts.done, 3);
});
