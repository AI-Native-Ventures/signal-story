// P1-T12: the Home screen. The look is checked by the board pixel check (pnpm -C desktop test:screens --grep admin/Main);
// this is what the screen promises: which parts a role sees, the empty page, the greeting, and what each link does.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";
import {
  chartDayTicks,
  chartScale,
  percentOf,
  stayedPercent,
} from "./Home.vm.ts";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});
const fixture = JSON.parse(
  readFileSync(
    fileURLToPath(
      new URL("../../../../ui-refs/fixtures/admin/Main.json", import.meta.url),
    ),
    "utf8",
  ),
);
const fromFixture = () => structuredClone(fixture);

/** What the relay answers in Phase 1: zeros and empty lists, no money for a role without it. */
function phaseOne(overrides = {}) {
  const vm = fromFixture();
  vm.needsCount = 0;
  vm.clients = {
    paying: 0,
    goal: 500,
    joinedThisMonth: 0,
    leftThisMonth: 0,
    monthStart: 0,
  };
  vm.money = { monthlyCents: 0, plansCents: 0, addOnsCents: 0, owedCents: 0 };
  vm.pipeline = {
    count: 0,
    worthCents: 0,
    expectedCents: 0,
    assumedPlanCents: 50000,
    usualClosePercent: 30,
  };
  vm.revenueChart = {
    month: "December",
    days: 31,
    points: [{ day: 1, cents: 0 }],
  };
  vm.needs = [];
  vm.funnel = {
    found: 0,
    offersSent: 0,
    saidBuildIt: 0,
    previewReady: 0,
    previewsBuilding: 0,
    opened: 0,
    paid: 0,
    handedToEntrepreneurs: 0,
    ignoredHours: 72,
  };
  vm.sending = null;
  vm.agentLines = {
    scout: null,
    messenger: null,
    designer: null,
    publisher: null,
    success: null,
    bookkeeper: null,
  };
  vm.entrepreneurs = {
    active: 0,
    callsWaiting: 0,
    closedThisMonth: 0,
    owedCents: 0,
    rows: [],
  };
  vm.comingUp = [];
  vm.newestClients = [];
  vm.addOns = null;
  return Object.assign(vm, overrides);
}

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
  const { HomeScreen } = await import("./Home.tsx");
  const view = rtl.render(createElement(HomeScreen, props));
  return { ...rtl, container: view.container, unmount: view.unmount };
}

const text = (container) => container.textContent.replace(/\s+/g, " ");

test("home_board: the board's page says what the board says", async () => {
  const t = await show({ vm: fromFixture() });
  const copy = text(t.container);
  for (const expected of [
    "Good morning, Ada",
    "Monday 7 December. 5 things need a person. Everything else is running.",
    "R27,500",
    "R25,300",
    "After R2,200 owed to entrepreneurs.",
    "97%",
    "1 of 34 left this month. That is 3% churn.",
    "R26,500",
    "9 of 210 offers became paying clients.",
    "Outreach number 1",
  ])
    assert.ok(copy.includes(expected), expected);
  assert.equal(t.container.querySelectorAll("h1").length, 1);
});

test("home_roles: no money tile, figure or owed amount is drawn for a role without the money view", async () => {
  const vm = fromFixture();
  vm.money = null;
  vm.pipeline.worthCents = null;
  vm.pipeline.expectedCents = null;
  vm.revenueChart = null;
  vm.entrepreneurs.owedCents = null;
  for (const row of vm.entrepreneurs.rows) row.owedCents = null;
  vm.addOns = null;
  // The server leaves money out of these lists for such a role; the screen draws what it is given.
  vm.comingUp = [];
  const t = await show({ vm });
  const copy = text(t.container);
  assert.ok(!copy.includes("Money each month"));
  assert.ok(!copy.includes("You keep"));
  assert.ok(!copy.includes("R27,500"));
  assert.ok(!copy.includes("R26,500"));
  assert.ok(!copy.includes("owed to entrepreneurs"));
  assert.ok(!copy.includes("New monthly revenue"));
  assert.ok(copy.includes("Paying clients"));
});

test("home_empty: Phase 1's zeros and empty lists draw a page, with a line where a list is empty", async () => {
  const t = await show({ vm: phaseOne() });
  const copy = text(t.container);
  assert.ok(copy.includes("Good morning, Ada"));
  assert.ok(copy.includes("Nothing needs a person right now."));
  assert.ok(!copy.includes("NaN") && !copy.includes("Infinity"));
  assert.ok(!copy.includes("undefined"));
  assert.equal(t.container.querySelectorAll("h1").length, 1);
});

test("home_greeting: the greeting follows the period the server sent", async () => {
  for (const [period, expected] of [
    ["morning", "Good morning, Ada"],
    ["afternoon", "Good afternoon, Ada"],
    ["evening", "Good evening, Ada"],
  ]) {
    const t = await show({ vm: { ...fromFixture(), period } });
    assert.equal(t.container.querySelector("h1").textContent, expected);
    t.unmount();
  }
});

test("home_subtitle: one thing, many things, none", async () => {
  const one = await show({ vm: { ...fromFixture(), needsCount: 1 } });
  assert.ok(text(one.container).includes("1 thing needs a person."));
  one.unmount();
  const none = await show({ vm: { ...fromFixture(), needsCount: 0 } });
  assert.ok(!text(none.container).includes("things need a person"));
  none.unmount();
});

test("home_links: Open, See all and the quick actions go where the parent sends them, and a Cmd-click is left to the browser", async () => {
  const went = [];
  const t = await show({
    vm: fromFixture(),
    onGo: (target, _event, id) => went.push([target, id]),
  });
  const byName = (name) =>
    [...t.container.querySelectorAll("a")].find((a) =>
      a.textContent.trim().startsWith(name),
    );
  t.fireEvent.click(t.container.querySelector("a[href='#/needs/need-1']"));
  t.fireEvent.click(byName("Find more businesses"));
  t.fireEvent.click(byName("Add an entrepreneur"));
  t.fireEvent.click(byName("Change a price or template"));
  assert.deepEqual(went, [
    ["need", "need-1"],
    ["find", undefined],
    ["addEntrepreneur", undefined],
    ["prices", undefined],
  ]);
  t.fireEvent.click(byName("Find more businesses"), { metaKey: true });
  assert.equal(went.length, 4);
});

test("home_search: Enter in the search box reports its trimmed text, and an empty box reports nothing", async () => {
  const searched = [];
  const t = await show({
    vm: fromFixture(),
    onSearch: (text) => searched.push(text),
  });
  const box = t.container.querySelector("input[type='search'], input");
  t.fireEvent.submit(box.closest("form"));
  assert.deepEqual(searched, []);
  t.fireEvent.change(box, { target: { value: "  Kasi Coals  " } });
  t.fireEvent.submit(box.closest("form"));
  assert.deepEqual(searched, ["Kasi Coals"]);
});

test("home_nav: Home is the current item and Needs a person carries the count", async () => {
  const t = await show({ vm: fromFixture() });
  const current = t.container.querySelector("nav [aria-current='page']");
  assert.equal(current.textContent.trim().startsWith("Home"), true);
  assert.ok(
    [...t.container.querySelectorAll("nav a")].some((a) =>
      /^Needs a person\s*5$/.test(a.textContent.trim()),
    ),
  );
});

test("home_figures: the shares and the chart scale the screen shows come from the data", () => {
  assert.equal(percentOf(0, 0), null);
  assert.equal(percentOf(1, 2), 50);
  assert.equal(stayedPercent({ monthStart: 0, leftThisMonth: 0 }), null);
  assert.equal(stayedPercent({ monthStart: 34, leftThisMonth: 1 }), 97);
  assert.equal(chartScale(0).stepCents >= 50000, true);
  const scale = chartScale(550000);
  assert.ok(scale.topCents >= 550000);
  assert.deepEqual(chartDayTicks(31), [1, 5, 10, 15, 20, 25, 31]);
});

test("home_route: it loads once, shows the loading page, then the screen; a failure offers Try again; a 403 says the role has no Home", async () => {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { HomeRoute } = await import("../shell/HomeRoute.tsx");
  const { SsApiError } = await import("../api/client.ts");

  let calls = 0;
  const load = () => {
    calls += 1;
    return Promise.resolve(fromFixture());
  };
  const opened = [];
  const ok = rtl.render(
    createElement(HomeRoute, {
      load,
      canary: true,
      onOpen: (path) => opened.push(path),
    }),
  );
  assert.ok(ok.container.textContent.includes("Loading Home"));
  await rtl.waitFor(() =>
    assert.ok(ok.container.textContent.includes("Good morning, Ada")),
  );
  assert.equal(calls, 1);
  rtl.fireEvent.click(ok.container.querySelector("a[href='#/needs/need-1']"));
  assert.deepEqual(opened, ["/needs/need-1"]);
  ok.unmount();

  // A release build: the links to sections that are not built are switched off (no address, no click), never a bounce.
  const releaseOpened = [];
  const release = rtl.render(
    createElement(HomeRoute, {
      load,
      canary: false,
      onOpen: (path) => releaseOpened.push(path),
    }),
  );
  await rtl.waitFor(() =>
    assert.ok(release.container.textContent.includes("Good morning, Ada")),
  );
  const seeAll = [...release.container.querySelectorAll("a")].find(
    (a) => a.textContent.trim() === "See all",
  );
  assert.equal(seeAll.getAttribute("aria-disabled"), "true");
  rtl.fireEvent.click(seeAll);
  const quick = [...release.container.querySelectorAll("a")].find((a) =>
    a.textContent.trim().startsWith("Find more businesses"),
  );
  assert.equal(quick.getAttribute("aria-disabled"), "true");
  assert.equal(quick.getAttribute("href"), null);
  // Focusable and announced as a disabled link (the library contract), not a bare anchor.
  assert.equal(quick.getAttribute("role"), "link");
  assert.equal(quick.getAttribute("tabindex"), "0");
  quick.focus();
  assert.equal(release.container.ownerDocument.activeElement, quick);
  rtl.fireEvent.click(quick);
  // Settings is built: its quick action stays a live link.
  const prices = [...release.container.querySelectorAll("a")].find((a) =>
    a.textContent.trim().startsWith("Change a price"),
  );
  assert.equal(prices.getAttribute("href"), "#/settings");
  rtl.fireEvent.click(prices);
  assert.deepEqual(releaseOpened, ["/settings"]);
  release.unmount();

  let attempts = 0;
  const flaky = () => {
    attempts += 1;
    return attempts === 1
      ? Promise.reject(new SsApiError("network_error"))
      : Promise.resolve(fromFixture());
  };
  const failing = rtl.render(
    createElement(HomeRoute, { load: flaky, onOpen: () => {} }),
  );
  await rtl.waitFor(() =>
    assert.ok(
      failing.container.textContent.includes("Home could not be loaded."),
    ),
  );
  rtl.fireEvent.click(rtl.within(failing.container).getByText("Try again"));
  await rtl.waitFor(() =>
    assert.ok(failing.container.textContent.includes("Good morning, Ada")),
  );
  failing.unmount();

  const denied = rtl.render(
    createElement(HomeRoute, {
      load: () => Promise.reject(new SsApiError("forbidden", { status: 403 })),
      onOpen: () => {},
    }),
  );
  await rtl.waitFor(() =>
    assert.ok(
      denied.container.textContent.includes("Your role does not include Home."),
    ),
  );
});

test("nav_routing_precedence: a prop on AdminNav wins over the routing the app provides", async () => {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const ui = await import("@signal-story/ui");
  const view = rtl.render(
    createElement(
      ui.AdminNavRoutingProvider,
      { value: { href: (id) => `#/from-context/${id}`, disabled: ["posts"] } },
      createElement(ui.AdminNav, {
        active: "home",
        href: (id) => `#/from-prop/${id}`,
      }),
    ),
  );
  const link = (name) =>
    [...view.container.querySelectorAll("a")].find(
      (a) => a.textContent.trim() === name,
    );
  assert.equal(link("Clients").getAttribute("href"), "#/from-prop/clients");
  // The disabled list was not given as a prop, so the context's applies.
  assert.equal(link("Posts").getAttribute("aria-disabled"), "true");
});
