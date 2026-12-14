// entrepreneur/Calls and CallsEmpty behaviour: the tab counts come from the server (not from the list on screen), rows keep
// the server's order, the earn label reads "if they pay" or "up to", and the builders turn the server's answers into the
// models. Pixels and exact copy: `pnpm -C portals/entrepreneur test:screens --grep Calls`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import {
  type CallsResponse,
  type CallsVm,
  callsVm,
  earnLabel,
  waitingAge,
} from "./Calls.vm.ts";
import type { CallsEmptyVm } from "./CallsEmpty.vm.ts";

const fixtureDir = path.resolve(
  import.meta.dirname,
  "../../../../ui-refs/fixtures/entrepreneur",
);
function read<T>(name: string): T {
  return JSON.parse(readFileSync(path.join(fixtureDir, name), "utf8"));
}
const calls = read<CallsVm>("Calls.json");
const empty = read<CallsEmptyVm>("CallsEmpty.json");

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

async function draw(which: "calls" | "empty", vm: CallsVm | CallsEmptyVm) {
  const { createElement } = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const opened: string[] = [];
  const onOpen = (href: string, event: { preventDefault(): void }) => {
    opened.push(href);
    event.preventDefault();
  };
  if (which === "calls") {
    const { CallsScreen } = await import("./Calls.tsx");
    render(createElement(CallsScreen, { vm: vm as CallsVm, onOpen }));
  } else {
    const { CallsEmptyScreen } = await import("./CallsEmpty.tsx");
    render(createElement(CallsEmptyScreen, { vm: vm as CallsEmptyVm, onOpen }));
  }
  return { opened, fireEvent, body: within(document.body) };
}

test("the tab counts are the server's 6, 2 and 9, not the four rows on screen", async () => {
  const { body } = await draw("calls", calls);
  assert.equal(calls.rows.length, 4);
  assert.ok(body.getByRole("link", { name: /^To call\s*6$/ }));
  assert.ok(body.getByRole("link", { name: /^Call backs\s*2$/ }));
  assert.ok(body.getByRole("link", { name: /^Done\s*9$/ }));
  assert.equal(
    body.getByRole("link", { name: /^To call/ }).getAttribute("aria-current"),
    "page",
  );
  assert.equal(
    body.getByRole("link", { name: /^Done/ }).getAttribute("aria-current"),
    null,
  );
});

test("rows keep the server's order and each links to its business", async () => {
  const { body } = await draw("calls", calls);
  const tabs = ["/calls/backs", "/calls/done"];
  const rows = body
    .getAllByRole("link")
    .filter(
      (a) =>
        (a.getAttribute("href") ?? "").startsWith("/calls/") &&
        !tabs.includes(a.getAttribute("href") ?? ""),
    );
  assert.deepEqual(
    rows.map((a) => a.getAttribute("href")),
    [
      "/calls/jozi-tiles",
      "/calls/corner-bakery",
      "/calls/mfura-upholstery",
      "/calls/bheki-auto-electric",
    ],
  );
  assert.ok(rows[0]?.textContent?.startsWith("Jozi Tiles"));
});

test("each row shows how long it waited, why it is here, where it is and what she earns", async () => {
  const { body } = await draw("calls", calls);
  assert.ok(body.getByText("40 min"));
  assert.ok(body.getByText("Asked for a person"));
  assert.ok(body.getByText("Preview not opened"));
  assert.equal(body.getAllByText("Offer ignored").length, 2);
  assert.ok(body.getByText("R50 a month if they pay"));
  assert.ok(body.getByText("R50 a month if she pays"));
  assert.equal(body.getAllByText("Up to R100 a month").length, 2);
});

test("a row, a tab and the tab bar report the link pressed", async () => {
  const { body, fireEvent, opened } = await draw("calls", calls);
  fireEvent.click(body.getByText("Corner Bakery"));
  fireEvent.click(body.getByRole("link", { name: /^Call backs/ }));
  fireEvent.click(body.getByRole("link", { name: "Earnings" }));
  assert.deepEqual(opened, [
    "/calls/corner-bakery",
    "/calls/backs",
    "/earnings",
  ]);
});

test("the top bar has the unread alerts count and the tab bar has Calls open", async () => {
  const { body } = await draw("calls", calls);
  assert.ok(body.getByRole("link", { name: "Alerts, 2 new" }));
  assert.equal(
    body.getByRole("link", { name: "Calls" }).getAttribute("aria-current"),
    "page",
  );
});

test("CallsEmpty: says there are no calls, keeps the counts, and offers Bring in a business", async () => {
  const { body, fireEvent, opened } = await draw("empty", empty);
  assert.ok(body.getByRole("heading", { name: "No calls right now" }));
  assert.ok(
    body.getByText("We message you when one lands. Most arrive before 10:00."),
  );
  assert.ok(body.getByRole("link", { name: /^To call\s*0$/ }));
  assert.ok(body.getByRole("link", { name: /^Done\s*4$/ }));
  const bring = body.getByRole("link", { name: "Bring in a business" });
  assert.equal(bring.getAttribute("href"), "/my-link");
  fireEvent.click(bring);
  assert.deepEqual(opened, ["/my-link"]);
});

test("waitingAge counts minutes, hours and days", () => {
  assert.equal(waitingAge(40), "40 min");
  assert.equal(waitingAge(60), "1 hour");
  assert.equal(waitingAge(180), "3 hours");
  assert.equal(waitingAge(24 * 60), "1 day");
  assert.equal(waitingAge(2 * 24 * 60 + 5), "2 days");
});

test("earnLabel says if they, she or he pays, or up to, from integer cents", () => {
  assert.equal(
    earnLabel({ kind: "if_pays", amount: 5000 }),
    "R50 a month if they pay",
  );
  assert.equal(
    earnLabel({ kind: "if_pays", amount: 5000, pronoun: "she" }),
    "R50 a month if she pays",
  );
  assert.equal(
    earnLabel({ kind: "if_pays", amount: 5000, pronoun: "he" }),
    "R50 a month if he pays",
  );
  assert.equal(
    earnLabel({ kind: "up_to", amount: 10000 }),
    "Up to R100 a month",
  );
  assert.equal(
    earnLabel({ kind: "if_pays", amount: 5050 }),
    "R50.50 a month if they pay",
  );
  assert.equal(
    earnLabel({ kind: "if_pays", amount: 5 }),
    "R0.05 a month if they pay",
  );
  assert.equal(
    earnLabel({ kind: "if_pays", amount: 0 }),
    "R0 a month if they pay",
  );
});

test("earnLabel rejects amounts that are not a non-negative integer number of cents, unknown pronouns and unknown kinds", () => {
  assert.equal(earnLabel({ kind: "if_pays", amount: 50.5 }), null);
  assert.equal(earnLabel({ kind: "if_pays", amount: -5000 }), null);
  assert.equal(earnLabel({ kind: "up_to", amount: Number.NaN }), null);
  assert.equal(
    earnLabel({
      kind: "if_pays",
      amount: 5000,
      pronoun: "it" as never,
    }),
    null,
  );
  assert.equal(earnLabel({ kind: "sometimes" as never, amount: 5000 }), null);
});

test("callsVm takes the counts from the answer, keeps the order and drops a reason it does not know", () => {
  const response: CallsResponse = {
    counts: { to_call: 6, call_backs: 2, done: 9 },
    waiting: [
      {
        id: "b",
        business: "B",
        place: "P",
        waitingMinutes: 10,
        reason: "offer_ignored",
        earn: { kind: "up_to", amount: 10000 },
      },
      {
        id: "x",
        business: "X",
        place: "P",
        waitingMinutes: 10,
        reason: "something_new",
        earn: { kind: "up_to", amount: 10000 },
      },
      {
        id: "a",
        business: "A",
        place: "P",
        waitingMinutes: 20,
        reason: "asked_for_person",
        earn: { kind: "if_pays", amount: 5000 },
      },
    ],
  };
  const vm = callsVm({ initials: "TM", unread: 2 }, response);
  assert.deepEqual(vm.chrome.counts, { toCall: 6, callBacks: 2, done: 9 });
  assert.deepEqual(
    vm.rows.map((r) => r.id),
    ["b", "a"],
  );
  assert.equal(vm.rows[1]?.earn, "R50 a month if they pay");
});

test("callsVm drops a row whose earn is not a valid whole-cent amount or pronoun", () => {
  const bad = (id: string, earn: CallsResponse["waiting"][number]["earn"]) => ({
    id,
    business: id.toUpperCase(),
    place: "P",
    waitingMinutes: 10,
    reason: "asked_for_person",
    earn,
  });
  const vm = callsVm(
    { initials: "TM", unread: 0 },
    {
      counts: { to_call: 5, call_backs: 0, done: 0 },
      waiting: [
        bad("frac", { kind: "if_pays", amount: 50.5 }),
        bad("neg", { kind: "if_pays", amount: -100 }),
        bad("pron", {
          kind: "if_pays",
          amount: 5000,
          pronoun: "it" as never,
        }),
        bad("ok", { kind: "if_pays", amount: 5000 }),
      ],
    },
  );
  assert.deepEqual(
    vm.rows.map((r) => r.id),
    ["ok"],
  );
});

test("a modified click on a tab is left to the browser and does not report the link pressed", async () => {
  const { body, fireEvent, opened } = await draw("calls", calls);
  fireEvent.click(body.getByRole("link", { name: /^Call backs/ }), {
    metaKey: true,
  });
  assert.deepEqual(opened, []);
  fireEvent.click(body.getByRole("link", { name: /^Call backs/ }), {
    ctrlKey: true,
  });
  assert.deepEqual(opened, []);
  fireEvent.click(body.getByRole("link", { name: /^Call backs/ }));
  assert.deepEqual(opened, ["/calls/backs"]);
});
