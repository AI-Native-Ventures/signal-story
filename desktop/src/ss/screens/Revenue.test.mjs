// P4-T15: the Revenue overview screen. The look is checked by the board pixel check
// (pnpm -C desktop test:screens --grep admin/Payments); this is what the screen promises and what a person does with it.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";
import {
  chartMax,
  collectedThisCycle,
  sourcesTotal,
  waterfallNow,
} from "./Revenue.vm.ts";
import {
  formatRand,
  formatRandCompact,
  formatRandSigned,
  percentOf,
} from "./randFormat.ts";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});
const fixture = JSON.parse(
  readFileSync(
    fileURLToPath(
      new URL(
        "../../../../ui-refs/fixtures/admin/Payments.json",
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
  const { RevenueScreen } = await import("./Revenue.tsx");
  const view = rtl.render(createElement(RevenueScreen, props));
  const rerender = (next) => view.rerender(createElement(RevenueScreen, next));
  return { ...rtl, container: view.container, rerender };
}

const tileOf = (container, label) => {
  for (const dl of container.querySelectorAll("dl")) {
    if (dl.querySelector("dt")?.textContent === label) {
      return [...dl.querySelectorAll("dd")].map((dd) => dd.textContent);
    }
  }
  throw new Error(`no tile ${label}`);
};

test("rand reads from whole cents with integers only", () => {
  assert.equal(formatRand(2_750_000), "R27,500");
  assert.equal(formatRand(48_333), "R483.33");
  assert.equal(formatRand(36_700), "R367");
  assert.equal(formatRand(0), "R0");
  assert.equal(formatRand(100_000_000), "R1,000,000");
  assert.equal(formatRand(-50_000), "-R500");
  assert.equal(formatRandSigned(550_000), "+R5,500");
  assert.equal(formatRandSigned(-50_000), "-R500");
  assert.equal(formatRandCompact(200_000), "R2k");
  assert.equal(formatRandCompact(550_000), "R5.5k");
  assert.equal(formatRandCompact(2_750_000), "R27.5k");
  assert.equal(formatRandCompact(95_000), "R950");
  assert.equal(
    formatRandCompact(1_999_900),
    "R19.9k",
    "never rounded up into the next tenth",
  );
  assert.equal(percentOf(1_900_000, 2_750_000), 69);
  assert.equal(percentOf(250_000, 2_750_000), 9);
  assert.equal(percentOf(1, 0), 0);
});

test("tiles: the five numbers and their captions, as drawn", async () => {
  const t = await show({ vm: fromFixture() });
  assert.deepEqual(tileOf(t.container, "Money each month"), [
    "R27,500",
    "Up R5,500 on November",
  ]);
  assert.deepEqual(tileOf(t.container, "Collected this cycle"), [
    "R23,100",
    "R20,200 on 25 Nov, R2,900 since",
  ]);
  assert.deepEqual(tileOf(t.container, "Next run, 25 December"), [
    "R27,500",
    "All 42 clients",
  ]);
  assert.deepEqual(tileOf(t.container, "Failed"), ["R1,800", "3 clients"]);
  assert.deepEqual(tileOf(t.container, "You keep"), [
    "R25,150",
    "After commission and credits",
  ]);
  assert.ok(t.screen.getByRole("button", { name: "Cycle: 26 Nov to 25 Dec" }));
  assert.ok(t.screen.getByRole("button", { name: "Export" }));
});

test("the money-each-month caption says down, and says same, when it is", async () => {
  const down = fromFixture();
  down.monthlyMoney.changeCents = -120_000;
  const t = await show({ vm: down });
  assert.deepEqual(tileOf(t.container, "Money each month"), [
    "R27,500",
    "Down R1,200 on November",
  ]);
  t.cleanup();
  const same = fromFixture();
  same.monthlyMoney.changeCents = 0;
  const u = await show({ vm: same });
  assert.deepEqual(tileOf(u.container, "Money each month"), [
    "R27,500",
    "Same as November",
  ]);
});

test("waterfall_adds_up: start plus new clients plus add-ons less cancelled is now", async () => {
  const vm = fromFixture();
  assert.equal(vm.waterfall.startCents, 2_200_000);
  assert.equal(vm.waterfall.newClientsCents, 550_000);
  assert.equal(vm.waterfall.addOnsCents, 50_000);
  assert.equal(vm.waterfall.cancelledCents, 50_000);
  assert.equal(waterfallNow(vm.waterfall), 2_750_000);
  const t = await show({ vm });
  const text = t.container.textContent;
  for (const word of [
    "Start of December",
    "R22,000",
    "+R5,500",
    "+R500",
    "-R500",
    "Now",
    "R27,500",
  ]) {
    assert.ok(text.includes(word), word);
  }
  // The "Now" figure follows the steps: it is computed, never a second copy.
  const moved = fromFixture();
  moved.waterfall.newClientsCents = 600_000;
  t.rerender({ vm: moved });
  assert.ok(t.container.textContent.includes("R28,000"));
});

test("the cycle total is the last run plus the first payments since", () => {
  assert.equal(collectedThisCycle(fromFixture()), 2_310_000);
});

test("sources: plans, add-ons and where clients came from, each with its clients and money", async () => {
  const vm = fromFixture();
  assert.equal(sourcesTotal(vm.sources), 2_750_000);
  assert.equal(
    vm.sources.channels.reduce((s, c) => s + c.cents, 0),
    2_750_000,
  );
  const t = await show({ vm });
  const bars = t.screen
    .getAllByRole("progressbar")
    .map((bar) => [
      bar.getAttribute("aria-label"),
      bar.getAttribute("aria-valuenow"),
    ]);
  assert.deepEqual(bars, [
    ["R500 plan", "69"],
    ["R1,500 plan", "22"],
    ["Add-ons", "9"],
    ["Closed by entrepreneurs", "47"],
    ["Signed up alone", "38"],
    ["Told by a friend", "7"],
    ["From the website", "7"],
  ]);
  const text = t.container.textContent;
  for (const word of [
    "R500 plan38 clients",
    "R19,000",
    "R1,500 plan4 clients",
    "R6,000",
    "Add-ons5 clients",
    "R2,500",
    "Closed by entrepreneurs22 clients",
    "R13,000",
    "Signed up alone14 clients",
    "R10,500",
    "Told by a friend3 clients",
    "From the website3 clients",
    "R2,000",
  ]) {
    assert.ok(
      text.replace(/\s+/g, "").includes(word.replace(/\s+/g, "")),
      word,
    );
  }
});

test("failed_by_stage and going out", async () => {
  const t = await show({ vm: fromFixture() });
  assert.equal(
    t.screen.getByRole("link", { name: /^Retrying/ }).textContent,
    "Retrying1 R800",
  );
  assert.equal(
    t.screen.getByRole("link", { name: /^Being called/ }).textContent,
    "Being called1 R500",
  );
  assert.equal(
    t.screen.getByRole("link", { name: /^Paused/ }).textContent,
    "Paused1 R500",
  );
  assert.equal(
    t.screen.getByRole("link", { name: /^Taken down/ }).textContent,
    "Taken down0 R0",
  );
  const fact = (label) =>
    [...t.container.querySelectorAll("dt")].find(
      (dt) => dt.textContent === label,
    ).nextElementSibling.textContent;
  assert.equal(fact("Entrepreneur commission"), "R1,800");
  assert.equal(fact("Entrepreneur support pay"), "R400");
  assert.equal(fact("Friend credits used"), "R150");
  assert.ok(t.screen.getByRole("link", { name: "See all 3" }));
  assert.ok(t.screen.getByRole("link", { name: "See payouts" }));
});

test("year_row and the payment tabs", async () => {
  const t = await show({ vm: fromFixture() });
  const years = t.screen.getByRole("table", { name: "Year by year" });
  const cells = [...years.querySelectorAll("tbody tr")[0].children].map(
    (c) => c.textContent,
  );
  assert.deepEqual(cells, [
    "2026So far",
    "R72,500",
    "R27,500",
    "42",
    "45",
    "3",
    "93%",
  ]);
  const chips = t.screen
    .getAllByRole("button")
    .filter((b) => b.hasAttribute("aria-pressed"))
    .map((b) => [b.textContent, b.getAttribute("aria-pressed")]);
  assert.deepEqual(chips, [
    ["All payments45", "true"],
    ["Paid28", "false"],
    ["Due14", "false"],
    ["Failed3", "false"],
  ]);
});

test("payments: the rows read as drawn, a paid one has Invoice and the others Open", async () => {
  const t = await show({ vm: fromFixture() });
  const table = t.screen.getByRole("table", { name: "Payments" });
  const rows = [...table.querySelectorAll("tbody tr")].map((tr) =>
    [...tr.children].map((c) => c.textContent),
  );
  assert.deepEqual(rows[0].slice(0, 6), [
    "8 Dec",
    "Jabu's Tyres",
    "First payment, 18 of 30 days",
    "R300",
    "Card",
    "Paid",
  ]);
  assert.deepEqual(
    rows.map((r) => r[2]),
    [
      "First payment, 18 of 30 days",
      "First payment, 21 of 30 days",
      "First payment, 22 of 30 days",
      "R500 plan, 1 add-on",
      "R500 plan, 1 add-on",
      "R1,500 plan",
    ],
  );
  assert.deepEqual(
    rows.map((r) => r[3]),
    ["R300", "R1,400", "R367", "R1,000", "R800", "R1,500"],
  );
  assert.deepEqual(
    rows.map((r) => r[5]),
    ["Paid", "Paid", "Paid", "Paid", "Failed", "Due"],
  );
  assert.equal(t.screen.getAllByRole("button", { name: /^Invoice/ }).length, 4);
  assert.equal(t.screen.getAllByRole("link", { name: /^Open/ }).length, 2);
  assert.ok(t.screen.getByText("1 to 6 of 45"));
});

test("the chart draws a bar for every month and its text alternative reads the money", async () => {
  const t = await show({ vm: fromFixture() });
  const caption = t.container.querySelector("caption");
  assert.equal(caption.textContent, "Money each month, Jan 2026 to Dec 2026");
  const dec = [...t.container.querySelectorAll("figure tbody tr")].pop();
  assert.equal(dec.textContent, "Dec 2026R27,500");
  assert.equal(t.container.querySelectorAll("figure rect").length, 12);
  assert.equal(chartMax(fromFixture().chart.bars), 2_750_000);
  assert.equal(chartMax([]), 1);
});

test("the range and the grouping report the choice; the one on follows the view model", async () => {
  const calls = [];
  const t = await show({
    vm: fromFixture(),
    onRange: (v) => calls.push(["range", v]),
    onGrain: (v) => calls.push(["grain", v]),
  });
  assert.equal(
    t.screen
      .getByRole("radio", { name: "12 months" })
      .getAttribute("aria-checked"),
    "true",
  );
  t.fireEvent.click(t.screen.getByRole("radio", { name: "Last year" }));
  t.fireEvent.click(t.screen.getByRole("radio", { name: "Quarters" }));
  assert.deepEqual(calls, [
    ["range", "last_year"],
    ["grain", "quarters"],
  ]);
  const next = fromFixture();
  next.chart.range = "all_time";
  next.chart.grain = "years";
  t.rerender({ vm: next });
  assert.equal(
    t.screen
      .getByRole("radio", { name: "All time" })
      .getAttribute("aria-checked"),
    "true",
  );
  assert.equal(
    t.screen
      .getByRole("radio", { name: "12 months" })
      .getAttribute("aria-checked"),
    "false",
  );
  assert.equal(
    t.screen.getByRole("radio", { name: "Years" }).getAttribute("aria-checked"),
    "true",
  );
});

test("Export runs once per press and says when it failed", async () => {
  const origError = console.error;
  console.error = () => {};
  try {
    let calls = 0;
    const t = await show({
      vm: fromFixture(),
      onExport: async () => {
        calls += 1;
        throw new Error("no");
      },
    });
    await t.act(async () =>
      t.fireEvent.click(t.screen.getByRole("button", { name: "Export" })),
    );
    assert.equal(calls, 1);
    assert.equal(
      (await t.screen.findByRole("alert")).textContent,
      "The export did not finish. Try again.",
    );
  } finally {
    console.error = origError;
  }
});

test("the cycle, plan and method buttons ask the parent to choose", async () => {
  const calls = [];
  const t = await show({
    vm: fromFixture(),
    onChoosePeriod: () => calls.push("period"),
    onChoosePlan: () => calls.push("plan"),
    onChooseMethod: () => calls.push("method"),
  });
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Cycle: 26 Nov to 25 Dec" }),
  );
  t.fireEvent.click(t.screen.getByRole("button", { name: "Plan" }));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Payment method" }));
  assert.deepEqual(calls, ["period", "plan", "method"]);
  const named = fromFixture();
  named.payments.plan = "R500 plan";
  named.payments.method = "debit_order";
  t.rerender({ vm: named });
  assert.equal(
    t.screen.getByRole("button", { name: "Plan" }).textContent,
    "R500 plan",
  );
  assert.equal(
    t.screen.getByRole("button", { name: "Payment method" }).textContent,
    "Debit order",
  );
});

test("a payment filter reports itself; the one already on does not; the search reports what is typed", async () => {
  const calls = [];
  const t = await show({
    vm: fromFixture(),
    onFilter: (f) => calls.push(["filter", f]),
    onSearch: (text) => calls.push(["search", text]),
  });
  t.fireEvent.click(t.screen.getByRole("button", { name: /^Failed/ }));
  t.fireEvent.click(t.screen.getByRole("button", { name: /^All payments/ }));
  t.fireEvent.change(
    t.screen.getByRole("searchbox", { name: "Search payments" }),
    { target: { value: "jabu" } },
  );
  assert.deepEqual(calls, [
    ["filter", "failed"],
    ["search", "jabu"],
  ]);
  const next = fromFixture();
  next.payments.filter = "due";
  t.rerender({ vm: next });
  assert.equal(
    t.screen.getByRole("button", { name: /^Due/ }).getAttribute("aria-pressed"),
    "true",
  );
});

test("Invoice reports that payment's id once, even when pressed twice; Open reports a plain click", async () => {
  const invoiced = [];
  const opened = [];
  let finish;
  const t = await show({
    vm: fromFixture(),
    onInvoice: (id) => {
      invoiced.push(id);
      return new Promise((resolve) => {
        finish = resolve;
      });
    },
    onOpenPayment: (id) => opened.push(id),
  });
  const invoice = t.screen.getByRole("button", {
    name: "Invoice Nomsa Beauty, 5 Dec",
  });
  t.fireEvent.click(invoice);
  t.fireEvent.click(invoice);
  assert.deepEqual(invoiced, ["pay-2"]);
  await t.act(async () => finish());
  const open = t.screen.getAllByRole("link", { name: /^Open/ })[0];
  assert.equal(open.getAttribute("href"), "#revenue/payments/pay-5");
  t.fireEvent.click(open);
  t.fireEvent.click(open, { shiftKey: true });
  assert.deepEqual(opened, ["pay-5"]);
});

test("the pager gives the cursor of the page asked for, and a side with no cursor is off", async () => {
  const pages = [];
  const t = await show({ vm: fromFixture(), onPage: (c) => pages.push(c) });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Previous" }));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Next" }));
  assert.deepEqual(pages, ["p0", "p2"]);
  const first = fromFixture();
  first.payments.page.previousCursor = null;
  t.rerender({ vm: first, onPage: (c) => pages.push(c) });
  const previous = t.screen.getByRole("button", { name: "Previous" });
  t.fireEvent.click(previous);
  assert.equal(previous.getAttribute("aria-disabled"), "true");
  assert.deepEqual(pages, ["p0", "p2"]);
});

test("the three tabs link to the three Revenue pages and a plain click reports the tab", async () => {
  const tabs = [];
  const t = await show({ vm: fromFixture(), onTab: (tab) => tabs.push(tab) });
  const nav = t.within(
    t.screen.getByRole("navigation", { name: "Revenue pages" }),
  );
  assert.equal(
    nav.getByRole("link", { name: "Overview" }).getAttribute("aria-current"),
    "page",
  );
  t.fireEvent.click(nav.getByRole("link", { name: "Leaving" }));
  t.fireEvent.click(nav.getByRole("link", { name: "Credits and refunds" }), {
    metaKey: true,
  });
  assert.deepEqual(tabs, ["leaving"]);
});

test("See all and See payouts report a plain click", async () => {
  const calls = [];
  const t = await show({
    vm: fromFixture(),
    onSeeFailed: () => calls.push("failed"),
    onSeePayouts: () => calls.push("payouts"),
  });
  t.fireEvent.click(t.screen.getByRole("link", { name: "See all 3" }));
  t.fireEvent.click(t.screen.getByRole("link", { name: "See payouts" }));
  assert.deepEqual(calls, ["failed", "payouts"]);
});

test("the four cycle cards and the four failed-stage tiles report a plain click with their id and leave a modified click to the browser", async () => {
  const calls = [];
  const t = await show({
    vm: fromFixture(),
    onOpenCycle: (id) => calls.push(["cycle", id]),
    onOpenFailedStage: (stage) => calls.push(["stage", stage]),
  });
  const at = (href) => t.container.querySelector(`a[href="${href}"]`);
  for (const id of ["last_run", "since", "failed", "next_run"]) {
    const link = at(`#revenue/${id}`);
    assert.ok(link, id);
    t.fireEvent.click(link);
    t.fireEvent.click(link, { metaKey: true });
  }
  for (const stage of ["retrying", "being_called", "paused", "taken_down"]) {
    const link = at(`#revenue/failed/${stage}`);
    assert.ok(link, stage);
    t.fireEvent.click(link);
    t.fireEvent.click(link, { ctrlKey: true });
  }
  assert.deepEqual(calls, [
    ["cycle", "last_run"],
    ["cycle", "since"],
    ["cycle", "failed"],
    ["cycle", "next_run"],
    ["stage", "retrying"],
    ["stage", "being_called"],
    ["stage", "paused"],
    ["stage", "taken_down"],
  ]);
});

test("the tiles take the keyboard: they are focusable links, and the click a browser makes for Enter (detail 0) is reported", async () => {
  const calls = [];
  const t = await show({
    vm: fromFixture(),
    onOpenCycle: (id) => calls.push(["cycle", id]),
    onOpenFailedStage: (stage) => calls.push(["stage", stage]),
  });
  const next = t.container.querySelector('a[href="#revenue/next_run"]');
  const paused = t.container.querySelector('a[href="#revenue/failed/paused"]');
  for (const link of [next, paused]) {
    link.focus();
    assert.equal(t.container.ownerDocument.activeElement, link);
    assert.equal(link.tabIndex, 0);
    t.fireEvent.keyDown(link, { key: "Enter" });
    t.fireEvent.click(link, { detail: 0 });
  }
  assert.deepEqual(calls, [
    ["cycle", "next_run"],
    ["stage", "paused"],
  ]);
});
