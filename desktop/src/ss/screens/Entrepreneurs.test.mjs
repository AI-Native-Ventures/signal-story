// P5-T15: the Entrepreneurs People page. The figures and people as drawn, the chips and the sort, the call queue, Share out sent
// once with its loading state, the money gone for someone who runs the day, and the six-tab frame every page shares.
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

/** The model of someone who runs the day: no money key anywhere. */
function runTheDay() {
  const vm = fromFixture("Entrepreneurs");
  vm.money = null;
  vm.people = vm.people.map(({ money, ...rest }) => rest);
  return vm;
}

async function show(props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { EntrepreneursScreen } = await import("./Entrepreneurs.tsx");
  const make = (p) =>
    createElement(EntrepreneursScreen, {
      vm: fromFixture("Entrepreneurs"),
      ...props,
      ...p,
    });
  const view = rtl.render(make({}));
  return { ...rtl, rerender: (p) => view.rerender(make(p)) };
}

const names = (t) =>
  t
    .within(t.screen.getByRole("table", { name: "People" }))
    .queryAllByRole("rowheader")
    // The two letters in the round picture are read by nobody (aria-hidden) but are in the text.
    .map((h) => h.textContent.replace(/^[A-Z]{2}/, ""));

test("the five tiles and the owed tile as drawn", async () => {
  const t = await show();
  const text = document.body.textContent;
  for (const word of [
    "Active",
    "3",
    "1 more joining",
    "Clients they closed",
    "22",
    "52% of all clients",
    "They bring in",
    "R13,000",
    "Calls waiting",
    "14",
    "Oldest: 1 day",
    "Calls that close",
    "1 in 5",
    "Up from 1 in 6",
    "Owed for December",
    "R2,200",
    "Paid on 31 December",
  ]) {
    assert.ok(text.includes(word), word);
  }
  assert.equal(t.screen.getAllByRole("term").length, 6);
});

test("the table has the 11 columns and the people with their figures", async () => {
  const t = await show();
  const table = t.screen.getByRole("table", { name: "People" });
  const heads = t.within(table).getAllByRole("columnheader");
  assert.equal(heads.length, 11);
  assert.deepEqual(
    heads.map((h) => h.textContent),
    [
      "Entrepreneur",
      "Status",
      "Calls waiting",
      "Calls this week",
      "Closed this month",
      "Closes",
      "Clients",
      "Supports",
      "Brings in a month",
      "Earns a month",
      "Last active",
    ],
  );
  assert.deepEqual(names(t), [
    "Thabo M.Tembisa",
    "Lerato K.Soweto",
    "Sipho N.Vosloorus",
    "Zanele D.Katlehong",
  ]);
  const thabo = t.within(table).getByText("Thabo M.").closest("tr");
  for (const word of [
    "Active",
    "22",
    "1 in 4",
    "10",
    "R6,000",
    "R1,000",
    "10 min ago",
  ]) {
    assert.ok(thabo.textContent.includes(word), word);
  }
  // The bar says how full the person is: 6 of 8.
  const bar = t.within(thabo).getByRole("progressbar");
  assert.equal(bar.getAttribute("aria-valuenow"), "6");
  assert.equal(bar.getAttribute("aria-valuemax"), "8");
});

test("the Joining chip shows only the person who has not signed", async () => {
  const log = [];
  const t = await show({ onFilter: (f) => log.push(f) });
  const group = t.screen.getByRole("group", { name: "Show people" });
  const chips = t.within(group).getAllByRole("button");
  assert.deepEqual(
    chips.map((c) => c.textContent),
    ["Everyone4", "Active3", "Joining1", "Paused0"],
  );
  assert.deepEqual(
    chips.map((c) => c.getAttribute("aria-pressed")),
    ["true", "false", "false", "false"],
  );
  t.fireEvent.click(chips[2]);
  assert.deepEqual(log, ["joining"]);
  assert.deepEqual(names(t), ["Zanele D.Katlehong"]);
  const row = t
    .within(t.screen.getByRole("table", { name: "People" }))
    .getByText("Zanele D.")
    .closest("tr");
  assert.ok(row.textContent.includes("Agreement not signed"));
  assert.ok(row.textContent.includes("Invited 5 Dec"));
  assert.equal(
    t
      .within(group)
      .getByRole("button", { name: /Joining/ })
      .getAttribute("aria-pressed"),
    "true",
  );
  // The chip already open does not report again.
  t.fireEvent.click(t.within(group).getByRole("button", { name: /Joining/ }));
  assert.equal(log.length, 1);
});

test("the chip follows a new model, and a rebuilt model with the same chip leaves the choice alone", async () => {
  const t = await show();
  const group = () => t.screen.getByRole("group", { name: "Show people" });
  t.fireEvent.click(t.within(group()).getByRole("button", { name: /Active/ }));
  assert.equal(names(t).length, 3);
  // The same model in a new object: the person's choice stays.
  t.rerender({ vm: fromFixture("Entrepreneurs") });
  assert.equal(names(t).length, 3);
  // A model that asks for another chip moves it.
  const vm = fromFixture("Entrepreneurs");
  vm.filter = "paused";
  t.rerender({ vm });
  assert.deepEqual(names(t), []);
});

test("sort orders by clients: Thabo 10, Lerato 8, Sipho 4, Zanele 0", async () => {
  const { sortPeople, visiblePeople } = await import("./Entrepreneurs.vm.ts");
  const vm = fromFixture("Entrepreneurs");
  const shuffled = [vm.people[3], vm.people[1], vm.people[0], vm.people[2]];
  assert.deepEqual(
    sortPeople(shuffled, "clients").map((p) => [p.name, p.clients]),
    [
      ["Thabo M.", 10],
      ["Lerato K.", 8],
      ["Sipho N.", 4],
      ["Zanele D.", 0],
    ],
  );
  assert.deepEqual(
    sortPeople(shuffled, "name").map((p) => p.name),
    ["Lerato K.", "Sipho N.", "Thabo M.", "Zanele D."],
  );
  assert.deepEqual(
    sortPeople(shuffled, "earns").map((p) => p.name),
    ["Thabo M.", "Lerato K.", "Sipho N.", "Zanele D."],
  );
  // The input is not changed.
  assert.equal(shuffled[0].name, "Zanele D.");
  assert.deepEqual(
    visiblePeople(vm.people, "joining", "clients").map((p) => p.name),
    ["Zanele D."],
  );
  // On screen, the model's sort draws the rows in that order and names itself in the dropdown.
  vm.people = shuffled;
  const t = await show({ vm });
  assert.deepEqual(names(t), [
    "Thabo M.Tembisa",
    "Lerato K.Soweto",
    "Sipho N.Vosloorus",
    "Zanele D.Katlehong",
  ]);
  assert.ok(t.screen.getByRole("button", { name: "Sort: clients" }));
});

test("the sort and month dropdowns report; a name opens its person", async () => {
  const log = [];
  const t = await show({
    onOpenSort: () => log.push("sort"),
    onOpenMonth: () => log.push("month"),
    onOpenPerson: (id) => log.push(`person ${id}`),
  });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Sort: clients" }));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Month" }));
  const table = t.screen.getByRole("table", { name: "People" });
  t.fireEvent.click(t.within(table).getByText("Lerato K."));
  assert.deepEqual(log, ["sort", "month", "person lerato"]);
});

test("the call queue: three reasons, three rows, the badges as drawn", async () => {
  const t = await show();
  const card = t.screen.getByRole("region", { name: "Call queue" });
  const text = card.textContent;
  for (const word of [
    "Offer ignored 72 hours6",
    "Preview unopened 72 hours7",
    "Asked for a person1",
    "Not given to anyone yet3",
    "Share out",
    "Called 3 times, no answer4",
    "Commission queries1",
    "Needs you",
  ]) {
    assert.ok(text.includes(word), word);
  }
  assert.ok(t.within(card).getByRole("link", { name: "Open queue" }));
});

test("Open queue and each reason report; a modified click is left to the browser", async () => {
  const log = [];
  const t = await show({ onOpenQueue: (reason) => log.push(reason ?? "all") });
  const card = t.screen.getByRole("region", { name: "Call queue" });
  t.fireEvent.click(t.within(card).getByRole("link", { name: "Open queue" }));
  t.fireEvent.click(t.within(card).getAllByRole("link")[1]);
  t.fireEvent.click(t.within(card).getAllByRole("link")[2]);
  t.fireEvent.click(t.within(card).getAllByRole("link")[3]);
  t.fireEvent.click(t.within(card).getAllByRole("link")[1], { ctrlKey: true });
  assert.deepEqual(log, [
    "all",
    "offerIgnored",
    "previewUnopened",
    "askedForPerson",
  ]);
});

test("Share out in the queue posts once and shows the loading state until it settles", async () => {
  let calls = 0;
  let finish;
  const t = await show({
    onShareOut: () => {
      calls += 1;
      return new Promise((resolve) => {
        finish = resolve;
      });
    },
  });
  const row = t.screen.getByRole("button", { name: "Share out" });
  assert.equal(row.getAttribute("aria-busy"), null);
  t.fireEvent.click(row);
  t.fireEvent.click(row);
  t.fireEvent.click(t.screen.getByRole("button", { name: "Share out calls" }));
  assert.equal(calls, 1);
  assert.equal(
    t.screen
      .getByRole("button", { name: "Share out" })
      .getAttribute("aria-busy"),
    "true",
  );
  assert.equal(
    t.screen
      .getByRole("button", { name: "Share out calls" })
      .getAttribute("aria-busy"),
    "true",
  );
  await t.act(async () => {
    finish();
  });
  assert.equal(
    t.screen
      .getByRole("button", { name: "Share out" })
      .getAttribute("aria-busy"),
    null,
  );
  t.fireEvent.click(t.screen.getByRole("button", { name: "Share out calls" }));
  assert.equal(calls, 2);
});

test("the header Share out calls posts once and says so when it fails", async () => {
  const error = console.error;
  console.error = () => {};
  try {
    let calls = 0;
    const t = await show({
      onShareOut: async () => {
        calls += 1;
        throw new Error("no");
      },
    });
    t.fireEvent.click(
      t.screen.getByRole("button", { name: "Share out calls" }),
    );
    await t.act(async () => {});
    assert.equal(calls, 1);
    assert.ok(
      document.body.textContent.includes(
        "The calls were not shared out. Try again.",
      ),
    );
  } finally {
    console.error = error;
  }
});

test("the payout card: the total, commission, support pay and each person, with its two buttons", async () => {
  const log = [];
  const t = await show({
    onPastPayouts: () => log.push("past"),
    onReviewAndPay: () => log.push("review"),
  });
  const card = t.screen.getByRole("region", { name: "December payout" });
  for (const word of [
    "Due 31 Dec",
    "R2,200",
    "CommissionR1,800",
    "Support pay, 2 clientsR400",
    "Thabo M.R1,000",
    "Lerato K.R800",
    "Sipho N.R400",
  ]) {
    assert.ok(card.textContent.includes(word), word);
  }
  t.fireEvent.click(
    t.within(card).getByRole("button", { name: "Past payouts" }),
  );
  t.fireEvent.click(
    t.within(card).getByRole("button", { name: "Review and pay" }),
  );
  assert.deepEqual(log, ["past", "review"]);
});

test("someone who runs the day sees Active, Calls waiting and Calls that close, and no money", async () => {
  const t = await show({ vm: runTheDay() });
  assert.deepEqual(
    t.screen.getAllByRole("term").map((x) => x.textContent),
    ["Active", "Calls waiting", "Calls that close"],
  );
  const table = t.screen.getByRole("table", { name: "People" });
  const heads = t
    .within(table)
    .getAllByRole("columnheader")
    .map((h) => h.textContent);
  assert.equal(heads.length, 9);
  assert.ok(!heads.includes("Brings in a month"));
  assert.ok(!heads.includes("Earns a month"));
  assert.equal(t.screen.queryByRole("region", { name: /payout/ }), null);
  // Not a rand sign followed by a digit anywhere on the page.
  assert.ok(
    !/R\s?\d/.test(document.body.textContent),
    document.body.textContent,
  );
  for (const word of [
    "They bring in",
    "Owed for",
    "Clients they closed",
    "Review and pay",
    "Past payouts",
  ]) {
    assert.ok(!document.body.textContent.includes(word), word);
  }
  // The rest of the page is still there.
  assert.ok(t.screen.getByRole("region", { name: "Call queue" }));
});

test("a close rate that fell says so, and one with no last month says nothing", async () => {
  const { closeTrend } = await import("./Entrepreneurs.vm.ts");
  assert.deepEqual(closeTrend(5, 6), { direction: "up", previous: 6 });
  assert.deepEqual(closeTrend(5, 4), { direction: "down", previous: 4 });
  assert.equal(closeTrend(5, 5), null);
  assert.equal(closeTrend(5, null), null);
  const vm = fromFixture("Entrepreneurs");
  vm.tiles.previousClosesOneIn = 4;
  const t = await show({ vm });
  assert.ok(document.body.textContent.includes("Down from 1 in 4"));
  vm.tiles.previousClosesOneIn = null;
  t.rerender({ vm });
  assert.ok(!document.body.textContent.includes("from 1 in"));
});

test("the frame: Entrepreneurs is current in the nav, the six tabs are named, People is the page, and another tab reports", async () => {
  const log = [];
  const t = await show({ onTab: (tab) => log.push(tab) });
  const nav = t.screen.getByRole("navigation", { name: "Admin" });
  assert.equal(
    t
      .within(nav)
      .getByRole("link", { name: "Entrepreneurs" })
      .getAttribute("aria-current"),
    "page",
  );
  const tabs = t.screen.getByRole("navigation", {
    name: "Entrepreneurs pages",
  });
  const links = t.within(tabs).getAllByRole("link");
  assert.deepEqual(
    links.map((l) => l.textContent),
    [
      "People",
      "Applications",
      "Trial calls",
      "Commission",
      "Payouts",
      "Support",
    ],
  );
  assert.equal(links[0].getAttribute("aria-current"), "page");
  t.fireEvent.click(links[1]);
  t.fireEvent.click(links[5]);
  assert.deepEqual(log, ["applications", "support"]);
  assert.equal(t.screen.getAllByRole("heading", { level: 1 }).length, 1);
});

test("the header: the month, Share out calls and Invite", async () => {
  const t = await show();
  assert.ok(
    t.screen
      .getByRole("button", { name: "Month" })
      .textContent.includes("December 2026"),
  );
  assert.ok(t.screen.getByRole("link", { name: "Invite" }));
});

test("Invite reports on a plain click; a modified click is left to the browser", async () => {
  const log = [];
  const t = await show({ onInvite: () => log.push("invite") });
  const invite = t.screen.getByRole("link", { name: "Invite" });
  assert.equal(invite.getAttribute("href"), "#entrepreneurs/invite");
  t.fireEvent.click(invite);
  t.fireEvent.click(invite, { ctrlKey: true });
  t.fireEvent.click(invite, { metaKey: true });
  assert.deepEqual(log, ["invite"]);
});

test("the money helpers write whole cents and days without a clock", async () => {
  const f = await import("./entrepreneursFormat.ts");
  assert.equal(f.rand(600000), "R6,000");
  assert.equal(f.rand(1250), "R12.50");
  assert.equal(f.rand(5), "R0.05");
  assert.equal(f.rand(0), "R0");
  assert.equal(f.rand(123456789), "R1,234,567.89");
  assert.equal(f.day("2026-12-31"), "31 December");
  assert.equal(f.day("2026-12-31", "short"), "31 Dec");
  assert.equal(f.monthYear("2026-12"), "December 2026");
  assert.equal(f.monthName("2026-12-01"), "December");
  assert.equal(f.day("soon"), "soon");
  // Every month, read from the locale (English now), long and short.
  const long = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
  ];
  long.forEach((name, i) => {
    const mm = String(i + 1).padStart(2, "0");
    assert.equal(f.monthName(`2026-${mm}`), name);
    assert.equal(f.day(`2026-${mm}-05`), `5 ${name}`);
    assert.equal(f.day(`2026-${mm}-05`, "short"), `5 ${name.slice(0, 3)}`);
    assert.equal(f.monthYear(`2026-${mm}-01`), `${name} 2026`);
  });
  // The first and last day of a month do not slip into the next or the one before, whatever the machine's zone.
  assert.equal(f.day("2026-01-01"), "1 January");
  assert.equal(f.day("2026-12-31"), "31 December");
  assert.equal(f.initials("Thabo M."), "TM");
  assert.equal(f.initials("Nomsa"), "N");
  assert.equal(f.initials("Royal Funeral Services"), "RF");
});
