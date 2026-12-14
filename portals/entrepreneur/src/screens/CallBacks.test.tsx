// entrepreneur/CallBacks behaviour: "Today, 14:00" for a time later today and "Thursday, 09:00" for a later day, both in
// Johannesburg time (UTC+2), the next one due is the open card, rows keep the server's order.
// Pixels and exact copy: `pnpm -C portals/entrepreneur test:screens --grep CallBacks`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import { type CallBacksVm, callBackWhen, callBacksVm } from "./CallBacks.vm.ts";

const fixture: CallBacksVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/entrepreneur/CallBacks.json",
    ),
    "utf8",
  ),
);

// Friday 11 December 2026, 10:00 in Johannesburg (08:00 UTC).
const NOW = Date.UTC(2026, 11, 11, 8, 0);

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

async function draw(vm: CallBacksVm) {
  const { createElement } = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const { CallBacksScreen } = await import("./CallBacks.tsx");
  const opened: string[] = [];
  render(
    createElement(CallBacksScreen, {
      vm,
      onOpen: (href: string, event: { preventDefault(): void }) => {
        opened.push(href);
        event.preventDefault();
      },
    }),
  );
  return { opened, fireEvent, body: within(document.body) };
}

test("14:00 today reads Today, 14:00 and a later day reads its weekday", () => {
  assert.equal(
    callBackWhen(Date.UTC(2026, 11, 11, 12, 0), NOW),
    "Today, 14:00",
  );
  assert.equal(
    callBackWhen(Date.UTC(2026, 11, 17, 7, 0), NOW),
    "Thursday, 09:00",
  );
});

test("the same weekday a week on is not today", () => {
  assert.equal(
    callBackWhen(Date.UTC(2026, 11, 18, 7, 0), NOW),
    "Friday, 09:00",
  );
});

test("the day is Johannesburg's: 22:30 UTC is already tomorrow there", () => {
  assert.equal(
    callBackWhen(Date.UTC(2026, 11, 11, 22, 30), NOW),
    "Saturday, 00:30",
  );
  assert.equal(
    callBackWhen(Date.UTC(2026, 11, 11, 21, 59), NOW),
    "Today, 23:59",
  );
});

test("callBacksVm keeps the server's order and marks only the first as the next one due", () => {
  const vm = callBacksVm(
    { initials: "TM", unread: 0 },
    {
      counts: { to_call: 6, call_backs: 2, done: 9 },
      callBacks: [
        {
          id: "a",
          business: "A",
          place: "P",
          at: Date.UTC(2026, 11, 11, 12, 0),
          note: "n1",
        },
        {
          id: "b",
          business: "B",
          place: "P",
          at: Date.UTC(2026, 11, 17, 7, 0),
          note: "n2",
        },
      ],
    },
    NOW,
  );
  assert.deepEqual(
    vm.rows.map((r) => [r.id, r.when, r.next]),
    [
      ["a", "Today, 14:00", true],
      ["b", "Thursday, 09:00", false],
    ],
  );
  assert.deepEqual(vm.chrome.counts, { toCall: 6, callBacks: 2, done: 9 });
});

test("the screen shows each business with its time and note, and the Call backs tab is open", async () => {
  const { body } = await draw(fixture);
  assert.ok(body.getByText("Today, 14:00"));
  assert.ok(body.getByText("Thursday, 09:00"));
  assert.ok(body.getByText("He was with a customer. Asked for after lunch."));
  assert.ok(body.getByText("Wants to ask her sister first."));
  assert.equal(
    body
      .getByRole("link", { name: /^Call backs/ })
      .getAttribute("aria-current"),
    "page",
  );
});

test("only the next one due is the open card, and rows link to their business", async () => {
  const { body, fireEvent, opened } = await draw(fixture);
  const first = body.getByText("Bheki Auto Electric").closest("a");
  const second = body.getByText("Sis Lindi Salon").closest("a");
  assert.equal(first?.getAttribute("aria-current"), "true");
  assert.equal(second?.getAttribute("aria-current"), null);
  assert.equal(second?.getAttribute("href"), "/calls/sis-lindi-salon");
  fireEvent.click(body.getByText("Sis Lindi Salon"));
  assert.deepEqual(opened, ["/calls/sis-lindi-salon"]);
});
