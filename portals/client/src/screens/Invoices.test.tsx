// Invoices and receipts behaviour (client/Payments, client/Invoice, and the holding page for the other tabs): rows
// come from the view model in order, "Load more" only when vm.next is set, Save as PDF is a link to vm.pdfUrl, My plan
// is the current tab and tapping Home goes to the holding route. The pixels and the exact copy are checked by
// `pnpm -C portals/client test:screens`; this file checks what a picture cannot.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import type { InvoiceVm } from "./Invoice.vm.ts";
import type { PaymentsVm } from "./Payments.vm.ts";

const fixtureDir = path.resolve(
  import.meta.dirname,
  "../../../../ui-refs/fixtures/client",
);
const read = <T,>(name: string): T =>
  JSON.parse(readFileSync(path.join(fixtureDir, `${name}.json`), "utf8"));
const payments = read<PaymentsVm>("Payments");
const invoice = read<InvoiceVm>("Invoice");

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

async function tools() {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  return {
    createElement,
    ...rtl,
    PaymentsScreen: (await import("./Payments.tsx")).PaymentsScreen,
    InvoiceScreen: (await import("./Invoice.tsx")).InvoiceScreen,
    HoldingScreen: (await import("./Holding.tsx")).HoldingScreen,
  };
}

const tabBar = () => {
  const nav = document.querySelector("nav");
  assert.ok(nav, "the tab bar");
  return nav;
};

test("payments: the rows are the view model's rows, in order, each a link to its invoice", async () => {
  const { createElement, render, within, PaymentsScreen } = await tools();
  const view = render(createElement(PaymentsScreen, { vm: payments }));
  const body = within(document.body);
  const rows = () => body.getAllByRole("link", { name: /Invoice and receipt/ });
  assert.deepEqual(
    rows().map((row) => row.textContent),
    [
      "25 November 2026R500. Invoice and receiptPaid",
      "25 October 2026R500. Invoice and receiptPaid",
      "8 October 2026R300. Invoice and receiptPaid",
    ],
  );
  assert.deepEqual(
    rows().map((row) => row.getAttribute("href")),
    ["/invoices/inv-3", "/invoices/inv-2", "/invoices/inv-1"],
  );
  assert.ok(body.getByText("25 December"));
  assert.ok(body.getByText("Next payment"));

  // A new list replaces the old one: nothing is kept from the first view model.
  view.rerender(
    createElement(PaymentsScreen, {
      vm: {
        ...payments,
        rows: [
          {
            id: "inv-9",
            date: "25 January 2027",
            amount: "R650",
            href: "/invoices/inv-9",
          },
        ],
      },
    }),
  );
  assert.deepEqual(
    rows().map((row) => row.textContent),
    ["25 January 2027R650. Invoice and receiptPaid"],
  );
});

test("payments: Load more appears only when vm.next is set, and hands the cursor back", async () => {
  const { createElement, render, within, fireEvent, PaymentsScreen } =
    await tools();
  const cursors: string[] = [];
  const view = render(
    createElement(PaymentsScreen, {
      vm: payments,
      onLoadMore: (cursor: string) => cursors.push(cursor),
    }),
  );
  const body = within(document.body);
  assert.equal(
    body.queryByRole("button", { name: "Load more" }) === null,
    true,
    "no next page, no button",
  );

  view.rerender(
    createElement(PaymentsScreen, {
      vm: { ...payments, next: "cursor-2" },
      onLoadMore: (cursor: string) => cursors.push(cursor),
    }),
  );
  fireEvent.click(body.getByRole("button", { name: "Load more" }));
  assert.deepEqual(cursors, ["cursor-2"]);

  view.rerender(
    createElement(PaymentsScreen, {
      vm: { ...payments, next: "cursor-3", loadingMore: true },
      onLoadMore: (cursor: string) => cursors.push(cursor),
    }),
  );
  fireEvent.click(body.getByRole("button", { name: "Load more" }));
  assert.deepEqual(
    cursors,
    ["cursor-2"],
    "a tap while a page is loading does nothing",
  );

  view.rerender(
    createElement(PaymentsScreen, { vm: { ...payments, next: undefined } }),
  );
  assert.equal(
    body.queryByRole("button", { name: "Load more" }) === null,
    true,
    "no next page again, no button",
  );
});

test("payments: no rows says so, and no next payment draws no block", async () => {
  const { createElement, render, within, PaymentsScreen } = await tools();
  const { nextPayment: _gone, ...rest } = payments;
  render(createElement(PaymentsScreen, { vm: { ...rest, rows: [] } }));
  const body = within(document.body);
  assert.ok(
    body.getByText(
      "No invoices yet. Your first one comes with your first payment.",
    ),
  );
  assert.equal(body.queryByText("Next payment"), null);
  assert.equal(
    body.queryAllByRole("link", { name: /Invoice and receipt/ }).length,
    0,
  );
});

test("payments: Change the business details calls onChangeDetails", async () => {
  const { createElement, render, within, fireEvent, PaymentsScreen } =
    await tools();
  let calls = 0;
  render(
    createElement(PaymentsScreen, {
      vm: payments,
      onChangeDetails: () => (calls += 1),
    }),
  );
  fireEvent.click(
    within(document.body).getByRole("button", {
      name: "Change the business details on my invoices",
    }),
  );
  assert.equal(calls, 1);
});

test("payments and invoice: My plan is the current tab, and tapping Home navigates to the holding route", async () => {
  const {
    createElement,
    render,
    within,
    fireEvent,
    PaymentsScreen,
    InvoiceScreen,
  } = await tools();
  for (const [name, element] of [
    [
      "payments",
      (onNavigate: (id: string, event: { preventDefault(): void }) => void) =>
        createElement(PaymentsScreen, { vm: payments, onNavigate }),
    ],
    [
      "invoice",
      (onNavigate: (id: string, event: { preventDefault(): void }) => void) =>
        createElement(InvoiceScreen, { vm: invoice, onNavigate }),
    ],
  ] as const) {
    const visited: string[] = [];
    const view = render(
      element((id, event) => {
        event.preventDefault();
        visited.push(id);
      }),
    );
    const bar = within(tabBar());
    const current = bar
      .getAllByRole("link")
      .filter((link) => link.getAttribute("aria-current") === "page");
    assert.deepEqual(
      current.map((link) => link.textContent),
      ["My plan"],
      `${name}: exactly one current tab, My plan`,
    );
    assert.deepEqual(
      bar.getAllByRole("link").map((link) => link.textContent),
      ["Home", "Posts", "Photos", "My plan"],
    );
    const home = bar.getByRole("link", { name: "Home" });
    assert.equal(
      home.getAttribute("href"),
      "/home",
      `${name}: Home is the holding route`,
    );
    fireEvent.click(home);
    assert.deepEqual(
      visited,
      ["home"],
      `${name}: the tap reaches onNavigate with the tab id`,
    );
    view.unmount();
  }
});

test("invoice: Save as PDF is a link to vm.pdfUrl and follows a new view model", async () => {
  const { createElement, render, within, InvoiceScreen } = await tools();
  const view = render(createElement(InvoiceScreen, { vm: invoice }));
  const body = within(document.body);
  const save = () => body.getByRole("link", { name: "Save as PDF" });
  assert.equal(save().getAttribute("href"), invoice.pdfUrl);
  view.rerender(
    createElement(InvoiceScreen, {
      vm: { ...invoice, pdfUrl: "/invoices/inv-4.pdf?sig=abc" },
    }),
  );
  assert.equal(save().getAttribute("href"), "/invoices/inv-4.pdf?sig=abc");
});

test("invoice: Send to WhatsApp calls onSendWhatsApp, and every figure is the view model's", async () => {
  const { createElement, render, within, fireEvent, InvoiceScreen } =
    await tools();
  let sent = 0;
  const view = render(
    createElement(InvoiceScreen, {
      vm: invoice,
      onSendWhatsApp: () => (sent += 1),
    }),
  );
  const body = within(document.body);
  fireEvent.click(body.getByRole("button", { name: "Send to WhatsApp" }));
  assert.equal(sent, 1);
  for (const text of [
    "INV-0003",
    "Kasi Coals",
    "R500.00",
    "Card ending 4821",
    "26 November to 25 December",
  ]) {
    assert.ok(body.getAllByText(text).length >= 1, text);
  }
  view.rerender(
    createElement(InvoiceScreen, {
      vm: {
        ...invoice,
        number: "INV-0007",
        total: "R1,500.00",
        paidWith: "Debit order",
      },
    }),
  );
  assert.ok(body.getByText("INV-0007"));
  assert.ok(body.getByText("Debit order"));
  assert.equal(body.queryByText("INV-0003"), null);
});

test("holding: each other tab opens a page with that tab current, and a way to the invoices", async () => {
  const { createElement, render, within, fireEvent, HoldingScreen } =
    await tools();
  for (const [tab, label] of [
    ["home", "Home"],
    ["posts", "Posts"],
    ["photos", "Photos"],
  ] as const) {
    const opened: unknown[] = [];
    const view = render(
      createElement(HoldingScreen, {
        tab,
        businessName: "Kasi Coals",
        onOpenPlan: (event: { preventDefault(): void; type: string }) => {
          event.preventDefault();
          opened.push(event.type);
        },
      }),
    );
    const body = within(document.body);
    assert.ok(body.getByText("Coming soon"));
    const current = within(tabBar())
      .getAllByRole("link")
      .filter((link) => link.getAttribute("aria-current") === "page");
    assert.deepEqual(
      current.map((link) => link.textContent),
      [label],
    );
    const plan = body.getByRole("link", { name: "See my invoices" });
    assert.equal(plan.getAttribute("href"), "/plan");
    fireEvent.click(plan);
    assert.equal(opened.length, 1);
    view.unmount();
  }
});
