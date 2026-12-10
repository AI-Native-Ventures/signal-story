// P5-T16: one entrepreneur. The figures, the calls and clients as drawn, Message, Pause that asks once and posts once, Give him
// calls that posts once and says how many, paging and chips that report, and the money gone for someone who runs the day.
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
  const vm = fromFixture("Entrepreneur");
  vm.money = null;
  vm.clients.rows = vm.clients.rows.map(({ money, ...rest }) => rest);
  return vm;
}

async function show(props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { EntrepreneurScreen } = await import("./Entrepreneur.tsx");
  const make = (p) =>
    createElement(EntrepreneurScreen, {
      vm: fromFixture("Entrepreneur"),
      ...props,
      ...p,
    });
  const view = rtl.render(make({}));
  return { ...rtl, rerender: (p) => view.rerender(make(p)) };
}

const rowOf = (t, table, name) => t.within(table).getByText(name).closest("tr");

test("the five figures as drawn: R800 commission and R200 support make R1,000", async () => {
  const t = await show();
  const text = document.body.textContent;
  for (const word of [
    "Clients",
    "10",
    "Brings in",
    "R6,000",
    "A month",
    "Earns",
    "R1,000",
    "R800 commission, R200 support",
    "Calls that close",
    "1 in 4",
    "Calls waiting",
    "6",
    "Oldest: 3 hours",
  ]) {
    assert.ok(text.includes(word), word);
  }
  assert.equal(t.screen.getAllByRole("term").length, 5);
  const { earnsCents } = await import("./Entrepreneur.vm.ts");
  assert.equal(earnsCents(fromFixture("Entrepreneur").money), 100000);
});

test("the header: the trail, his name and state, and the three actions", async () => {
  const t = await show();
  assert.equal(t.screen.getAllByRole("heading", { level: 1 }).length, 1);
  assert.equal(
    t.screen.getByRole("heading", { level: 1 }).textContent,
    "TMThabo M.",
  );
  assert.ok(document.body.textContent.includes("Active"));
  const trail = t.screen.getByRole("navigation", { name: "Breadcrumb" });
  assert.ok(t.within(trail).getByRole("link", { name: "Entrepreneurs" }));
  for (const name of ["Message", "Pause", "Give him calls"]) {
    assert.ok(
      t.screen.getByRole(name === "Message" ? "link" : "button", { name }),
      name,
    );
  }
});

test("His calls: three rows with the reason, the tries and the wait, and Open brief for each", async () => {
  const log = [];
  const t = await show({ onOpenBrief: (id) => log.push(id) });
  const table = t.screen.getByRole("table", { name: "His calls" });
  const rows = t.within(table).getAllByRole("row").slice(1);
  assert.deepEqual(
    rows.map((r) => r.textContent.replace(/\s+/g, " ")),
    [
      "Corner BakeryTembisaPreview unopened 72 hours0 of 33 hoursOpen brief Corner Bakery",
      "Mfura UpholsterySowetoOffer ignored 72 hours1 of 31 dayOpen brief Mfura Upholstery",
      "Jozi TilesTembisaAsked for a person0 of 340 minOpen brief Jozi Tiles",
    ],
  );
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Open brief Mfura Upholstery" }),
  );
  assert.deepEqual(log, ["call-2"]);
});

test("His calls chips: Waiting 6 is on, Done this week 22 reports, the open one does not", async () => {
  const log = [];
  const t = await show({ onCallsView: (v) => log.push(v) });
  const group = t.screen.getByRole("group", { name: "Show calls" });
  const chips = t.within(group).getAllByRole("button");
  assert.deepEqual(
    chips.map((c) => c.textContent),
    ["Waiting6", "Done this week22"],
  );
  assert.deepEqual(
    chips.map((c) => c.getAttribute("aria-pressed")),
    ["true", "false"],
  );
  t.fireEvent.click(chips[0]);
  assert.deepEqual(log, []);
  t.fireEvent.click(chips[1]);
  assert.deepEqual(log, ["done"]);
  // The view is the model's: the chip moves when the caller sends the next model.
  const vm = fromFixture("Entrepreneur");
  vm.calls.view = "done";
  t.rerender({ vm });
  assert.deepEqual(
    t
      .within(group)
      .getAllByRole("button")
      .map((c) => c.getAttribute("aria-pressed")),
    ["false", "true"],
  );
});

test("both lists say where they stand and page by direction; a first page has no Previous", async () => {
  const calls = [];
  const clients = [];
  const t = await show({
    onCallsPage: (d) => calls.push(d),
    onClientsPage: (d) => clients.push(d),
  });
  assert.ok(document.body.textContent.includes("1 to 3 of 6"));
  assert.ok(document.body.textContent.includes("1 to 4 of 10"));
  const nexts = t.screen.getAllByRole("button", { name: "Next" });
  const prevs = t.screen.getAllByRole("button", { name: "Previous" });
  assert.equal(nexts.length, 2);
  assert.equal(prevs[0].getAttribute("aria-disabled"), "true");
  t.fireEvent.click(prevs[0]);
  t.fireEvent.click(prevs[1]);
  t.fireEvent.click(nexts[0]);
  t.fireEvent.click(nexts[1]);
  assert.deepEqual(calls, ["next"]);
  assert.deepEqual(clients, ["next"]);
  const vm = fromFixture("Entrepreneur");
  vm.calls.page = {
    from: 4,
    to: 6,
    total: 6,
    hasPrevious: true,
    hasNext: false,
  };
  t.rerender({ vm });
  const after = t.screen.getAllByRole("button", { name: "Next" })[0];
  assert.equal(after.getAttribute("aria-disabled"), "true");
  t.fireEvent.click(t.screen.getAllByRole("button", { name: "Previous" })[0]);
  assert.deepEqual(calls, ["next", "previous"]);
});

test("His clients: Tembisa Glass got the payment, 10% of R500, pays R1,000, he earns R50; Vuka Car Sound is paused and earns R0", async () => {
  const t = await show();
  const table = t.screen.getByRole("table", { name: "His clients" });
  const glass = rowOf(t, table, "Tembisa Glass").textContent;
  for (const word of [
    "Got the payment, 10% of R500",
    "Client added We post for you alone",
    "R1,000",
    "R50",
    "Paid",
  ]) {
    assert.ok(glass.includes(word), word);
  }
  const vuka = rowOf(t, table, "Vuka Car Sound").textContent;
  for (const word of [
    "Got the payment, 10%",
    "R500",
    "R0",
    "Paused, not paying",
  ]) {
    assert.ok(vuka.includes(word), word);
  }
  const nomsa = rowOf(t, table, "Nomsa Beauty").textContent;
  assert.ok(nomsa.includes("Brought her in, 30%"));
  assert.ok(nomsa.includes("Also her support person"));
  assert.ok(
    rowOf(t, table, "Mzansi Braai Spot").textContent.includes(
      "Got the yes and the payment, 20%",
    ),
  );
});

test("the agreement, payouts and contact cards as drawn", async () => {
  const log = [];
  const t = await show({ onViewAgreement: () => log.push("agreement") });
  const agreement = t.screen.getByRole("region", { name: "Agreement" });
  for (const word of [
    "Signed",
    "Signed on12 October",
    "Commission10% for each stage",
    "Upgrades countOnly for clients he supports",
    "Support pay" + "R200 a client a month",
    "Paid whileThe client keeps paying",
  ]) {
    assert.ok(agreement.textContent.includes(word), word);
  }
  t.fireEvent.click(
    t.within(agreement).getByRole("button", { name: "View agreement" }),
  );
  assert.deepEqual(log, ["agreement"]);
  const payouts = t.screen.getByRole("region", { name: "Payouts" });
  for (const word of [
    "December Due 31 DecR1,000",
    "November PaidR800",
    "October PaidR400",
  ]) {
    assert.ok(payouts.textContent.includes(word), word);
  }
  const contact = t.screen.getByRole("region", { name: "Contact" });
  for (const word of [
    "WhatsApp072 555 0114",
    "AreaTembisa",
    "Bank detailsOn file",
  ]) {
    assert.ok(contact.textContent.includes(word), word);
  }
});

test("Message is a WhatsApp link; with a handler a plain click hands the link over, a modified click is left to the browser", async () => {
  const urls = [];
  const t = await show({ onMessage: (url) => urls.push(url) });
  const link = t.screen.getByRole("link", { name: "Message" });
  assert.equal(link.getAttribute("href"), "https://wa.me/27725550114");
  t.fireEvent.click(link);
  t.fireEvent.click(link, { ctrlKey: true });
  assert.deepEqual(urls, ["https://wa.me/27725550114"]);
});

test("Pause asks once, then posts once however many times the confirmation is pressed", async () => {
  let posts = 0;
  let finish;
  const t = await show({
    onPause: () => {
      posts += 1;
      return new Promise((resolve) => {
        finish = resolve;
      });
    },
  });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Pause" }));
  // The question is on screen; nothing is posted yet.
  const dialog = t.screen.getByRole("dialog", { name: "Pause Thabo M.?" });
  assert.equal(posts, 0);
  const confirm = t.within(dialog).getByRole("button", { name: "Pause" });
  t.fireEvent.click(confirm);
  t.fireEvent.click(confirm);
  assert.equal(posts, 1);
  assert.equal(confirm.getAttribute("aria-busy"), "true");
  await t.act(async () => {
    finish();
  });
  assert.equal(t.screen.queryByRole("dialog"), null);
  assert.equal(posts, 1);
});

test("Cancel in the pause question posts nothing and closes it", async () => {
  let posts = 0;
  const t = await show({
    onPause: () => {
      posts += 1;
    },
  });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Pause" }));
  t.fireEvent.click(
    t
      .within(t.screen.getByRole("dialog"))
      .getByRole("button", { name: "Cancel" }),
  );
  assert.equal(t.screen.queryByRole("dialog"), null);
  assert.equal(posts, 0);
});

test("a refused pause keeps the question open and says so", async () => {
  const error = console.error;
  console.error = () => {};
  try {
    const t = await show({
      onPause: async () => {
        throw new Error("no");
      },
    });
    t.fireEvent.click(t.screen.getByRole("button", { name: "Pause" }));
    t.fireEvent.click(
      t
        .within(t.screen.getByRole("dialog"))
        .getByRole("button", { name: "Pause" }),
    );
    await t.act(async () => {});
    const dialog = t.screen.getByRole("dialog");
    assert.ok(dialog.textContent.includes("He was not paused. Try again."));
  } finally {
    console.error = error;
  }
});

test("Pause and Give him calls are off for someone who is not active", async () => {
  const vm = fromFixture("Entrepreneur");
  vm.person.state = "paused";
  vm.person.stateText = "Paused";
  const t = await show({ vm });
  assert.equal(
    t.screen
      .getByRole("button", { name: "Pause" })
      .getAttribute("aria-disabled"),
    "true",
  );
  assert.equal(
    t.screen
      .getByRole("button", { name: "Give him calls" })
      .getAttribute("aria-disabled"),
    "true",
  );
});

test("Give him calls posts once, shows the loading state, then says how many he was given", async () => {
  let posts = 0;
  let finish;
  const t = await show({
    onGiveCalls: () => {
      posts += 1;
      return new Promise((resolve) => {
        finish = resolve;
      });
    },
  });
  const button = t.screen.getByRole("button", { name: "Give him calls" });
  t.fireEvent.click(button);
  t.fireEvent.click(button);
  assert.equal(posts, 1);
  assert.equal(button.getAttribute("aria-busy"), "true");
  assert.ok(!document.body.textContent.includes("Gave him"));
  await t.act(async () => {
    finish({ given: 3 });
  });
  assert.equal(button.getAttribute("aria-busy"), null);
  assert.ok(document.body.textContent.includes("Gave him 3 calls"));
  // Another press posts again and the new count replaces the old.
  t.fireEvent.click(button);
  assert.equal(posts, 2);
  await t.act(async () => {
    finish({ given: 1 });
  });
  assert.ok(document.body.textContent.includes("Gave him 1 call"));
  assert.ok(!document.body.textContent.includes("Gave him 3 calls"));
});

test("Give him calls that fails says so and can be tried again", async () => {
  const error = console.error;
  console.error = () => {};
  try {
    let posts = 0;
    const t = await show({
      onGiveCalls: async () => {
        posts += 1;
        throw new Error("no");
      },
    });
    t.fireEvent.click(t.screen.getByRole("button", { name: "Give him calls" }));
    await t.act(async () => {});
    assert.ok(
      document.body.textContent.includes("No calls were given. Try again."),
    );
    t.fireEvent.click(t.screen.getByRole("button", { name: "Give him calls" }));
    assert.equal(posts, 2);
  } finally {
    console.error = error;
  }
});

test("someone who runs the day: no Brings in, no Earns, no money columns, no payouts, no rand sign anywhere", async () => {
  const t = await show({ vm: runTheDay() });
  assert.deepEqual(
    t.screen.getAllByRole("term").map((x) => x.textContent),
    ["Clients", "Calls that close", "Calls waiting"],
  );
  const table = t.screen.getByRole("table", { name: "His clients" });
  const heads = t
    .within(table)
    .getAllByRole("columnheader")
    .map((h) => h.textContent);
  assert.deepEqual(heads, ["Client"]);
  assert.equal(t.screen.queryByRole("region", { name: "Payouts" }), null);
  assert.ok(
    !/R\s?\d/.test(document.body.textContent),
    document.body.textContent,
  );
  for (const word of [
    "Commission",
    "Support pay",
    "Upgrades count",
    "Paid while",
    "Brings in",
    "Earns",
  ]) {
    assert.ok(!document.body.textContent.includes(word), word);
  }
  // What is not money stays.
  assert.ok(
    t.screen
      .getByRole("region", { name: "Agreement" })
      .textContent.includes("Signed on12 October"),
  );
  assert.ok(t.screen.getByRole("region", { name: "Contact" }));
});

test("a close rate not known yet says so instead of a number", async () => {
  const vm = fromFixture("Entrepreneur");
  vm.tiles.closesOneIn = null;
  await show({ vm });
  assert.ok(document.body.textContent.includes("None yet"));
});
