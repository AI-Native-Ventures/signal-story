// P4-T16: the Revenue Credits and refunds screen. The look is checked by the board pixel check
// (pnpm -C desktop test:screens --grep admin/Credits); this is what the screen promises and what a person does with it.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";
import { creditLeft } from "./RevenueCredits.vm.ts";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});
const fixture = JSON.parse(
  readFileSync(
    fileURLToPath(
      new URL(
        "../../../../ui-refs/fixtures/admin/Credits.json",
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
  const { RevenueCreditsScreen } = await import("./RevenueCredits.tsx");
  const view = rtl.render(createElement(RevenueCreditsScreen, props));
  const rerender = (next) =>
    view.rerender(createElement(RevenueCreditsScreen, next));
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
const rowTexts = (table) =>
  [...table.querySelectorAll("tbody tr")].map((tr) =>
    [...tr.children].map((c) => c.textContent),
  );

test("credits: the three tiles", async () => {
  const t = await show({ vm: fromFixture() });
  assert.deepEqual(tileOf(t.container, "Friend credits owed"), [
    "R450",
    "3 clients",
  ]);
  assert.deepEqual(tileOf(t.container, "Credits used this cycle"), ["R150"]);
  assert.deepEqual(tileOf(t.container, "Refunds this cycle"), [
    "R300",
    "1 payment",
  ]);
});

test("a count of one reads as one, not as a plural", async () => {
  const vm = fromFixture();
  vm.clientsOwed = 1;
  vm.refundsThisCycle.payments = 2;
  const t = await show({ vm });
  assert.deepEqual(tileOf(t.container, "Friend credits owed"), [
    "R450",
    "1 client",
  ]);
  assert.deepEqual(tileOf(t.container, "Refunds this cycle"), [
    "R300",
    "2 payments",
  ]);
});

test("credits: Sbu's Car Wash has R450 and uses none; what is left is the credit less what was used", async () => {
  const t = await show({ vm: fromFixture() });
  const rows = rowTexts(
    t.screen.getByRole("table", { name: "Friend credits" }),
  );
  assert.deepEqual(rows[1], [
    "SCSbu's Car Wash",
    "Nomsa Beauty",
    "R450",
    "R0",
    "R450",
  ]);
  assert.deepEqual(rows[0].slice(2), ["R150", "R150", "R0"]);
  assert.equal(creditLeft({ creditCents: 45_000, usedCents: 0 }), 45_000);
  assert.equal(creditLeft({ creditCents: 15_000, usedCents: 15_000 }), 0);
  assert.equal(
    creditLeft({ creditCents: 15_000, usedCents: 20_000 }),
    0,
    "never below zero",
  );
  const moved = fromFixture();
  moved.credits[1].usedCents = 10_000;
  t.rerender({ vm: moved });
  const again = rowTexts(
    t.screen.getByRole("table", { name: "Friend credits" }),
  );
  assert.deepEqual(again[1].slice(2), ["R450", "R100", "R350"]);
});

test("refunds: the 2 Dec refund of R300 to Dube Spares, charged twice, is Refunded", async () => {
  const t = await show({ vm: fromFixture() });
  const rows = rowTexts(t.screen.getByRole("table", { name: "Refunds" }));
  assert.equal(rows.length, 1);
  assert.deepEqual(rows[0].slice(0, 5), [
    "2 Dec",
    "DSDube Spares",
    "R300",
    "Charged twice",
    "Refunded",
  ]);
  assert.match(rows[0][5], /^Open/);
});

test("Open on a refund reports a plain click with its id; Refund a payment reports a plain click", async () => {
  const calls = [];
  const t = await show({
    vm: fromFixture(),
    onOpenRefund: (id) => calls.push(["open", id]),
    onRefundPayment: () => calls.push(["refund"]),
  });
  const open = t.screen.getByRole("link", { name: "Open Dube Spares, 2 Dec" });
  t.fireEvent.click(open);
  t.fireEvent.click(open, { metaKey: true });
  const refund = t.screen.getByRole("link", { name: "Refund a payment" });
  t.fireEvent.click(refund);
  t.fireEvent.click(refund, { shiftKey: true });
  assert.deepEqual(calls, [["open", "refund-1"], ["refund"]]);
});

test("the header: the cycle, Export and the Revenue tabs work as on Overview", async () => {
  const calls = [];
  const t = await show({
    vm: fromFixture(),
    onChoosePeriod: () => calls.push("period"),
    onExport: () => calls.push("export"),
    onTab: (tab) => calls.push(`tab:${tab}`),
  });
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Cycle: 26 Nov to 25 Dec" }),
  );
  t.fireEvent.click(t.screen.getByRole("button", { name: "Export" }));
  const nav = t.within(
    t.screen.getByRole("navigation", { name: "Revenue pages" }),
  );
  assert.equal(
    nav
      .getByRole("link", { name: "Credits and refunds" })
      .getAttribute("aria-current"),
    "page",
  );
  t.fireEvent.click(nav.getByRole("link", { name: "Overview" }));
  assert.deepEqual(calls, ["period", "export", "tab:overview"]);
});
