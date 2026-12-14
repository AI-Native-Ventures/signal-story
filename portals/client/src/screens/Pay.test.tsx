// client/Pay behaviour: the amount on Pay comes from the view model (and follows a new quote), Pay waits for the terms tick
// and for a way to pay, only the ways the view model lists are drawn, picks follow a new view model, and Pay posts the
// hosted PayFast form with a real form POST (hidden inputs in order, no fetch). The pixels and exact copy are checked by
// `pnpm -C portals/client test:screens` (visual entry client/Pay).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, beforeEach, test } from "node:test";
import { JSDOM } from "jsdom";
import type { PayChoice, PayPicks, PayVm } from "./Pay.vm.ts";

const fixture: PayVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/client/Pay.json",
    ),
    "utf8",
  ),
);
const vmWith = (patch: Partial<PayVm>): PayVm => ({ ...fixture, ...patch });

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

/** What the spy on form.submit saw, taken at the moment of the call (the form is removed afterwards). */
type Posted = {
  method: string | null;
  action: string;
  hidden: boolean;
  connected: boolean;
  inputs: { type: string; name: string; value: string }[];
};
let posted: Posted[] = [];
let order: string[] = [];
const realSubmit = dom.window.HTMLFormElement.prototype.submit;
let fetched = 0;

before(() => {
  Object.assign(globalThis, {
    document: dom.window.document,
    window: dom.window,
    HTMLElement: dom.window.HTMLElement,
    Node: dom.window.Node,
    IS_REACT_ACT_ENVIRONMENT: true,
    // Any fetch is a failure: Pay is a page load, not a request from the screen.
    fetch: () => {
      fetched += 1;
      throw new Error("the Pay screen must not fetch");
    },
  });
});

beforeEach(() => {
  posted = [];
  order = [];
  fetched = 0;
  dom.window.HTMLFormElement.prototype.submit = function submit(
    this: HTMLFormElement,
  ) {
    order.push("submit");
    posted.push({
      method: this.getAttribute("method"),
      action: this.getAttribute("action") ?? "",
      hidden: this.hidden === true,
      connected: this.isConnected,
      inputs: [...this.querySelectorAll("input")].map((input) => ({
        type: input.type,
        name: input.name,
        value: input.value,
      })),
    });
  };
});

afterEach(async () => {
  dom.window.HTMLFormElement.prototype.submit = realSubmit;
  const { cleanup } = await import("@testing-library/react");
  cleanup();
});

after(() => dom.window.close());

async function draw(
  vm: PayVm,
  handlers: {
    onBack?: (event: { type: string; preventDefault(): void }) => void;
    onTerms?: (event: { type: string; preventDefault(): void }) => void;
  } = {},
) {
  const { createElement } = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const { PayScreen } = await import("./Pay.tsx");
  const changed: PayPicks[] = [];
  const paid: PayChoice[] = [];
  const props = {
    onChange: (picks: PayPicks) => changed.push(picks),
    onPay: (choice: PayChoice) => {
      order.push("onPay");
      paid.push(choice);
    },
    ...handlers,
  };
  const view = render(createElement(PayScreen, { vm, ...props }));
  // `show` hands the same screen a new view model, as the app does when the quote or the checkout changes.
  const show = (next: PayVm) =>
    view.rerender(createElement(PayScreen, { vm: next, ...props }));
  const body = within(document.body);
  const pay = () => body.getByRole("button", { name: /^Pay / });
  const terms = () =>
    body.getByRole("checkbox", { name: /terms and privacy notice/ });
  const whatsapp = () =>
    body.getByRole("checkbox", {
      name: /WhatsApp when there is something new/,
    });
  return {
    ...view,
    show,
    changed,
    paid,
    fireEvent,
    body,
    pay,
    terms,
    whatsapp,
  };
}

test("the quote block, the number, the ways to pay and the two ticks, as the board draws them", async () => {
  const { body, terms, whatsapp } = await draw(fixture);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Start your plan",
  );
  const rows = [...document.querySelectorAll("main > div > div")]
    .slice(0, 4)
    .map((row) => row.textContent);
  assert.deepEqual(rows, [
    "PlanWebsite and 3 posts a week",
    "Today, for 8 to 25 DecemberR300",
    "Then on the 25th of each monthR500",
    "Your number082 555 0142",
  ]);
  assert.deepEqual(
    ["Bank card", "Debit order"].map((name) =>
      body
        .getByRole("button", { name: new RegExp(`^${name}`) })
        .getAttribute("aria-pressed"),
    ),
    ["true", "false"],
  );
  assert.equal(terms().getAttribute("aria-checked"), "true");
  assert.equal(whatsapp().getAttribute("aria-checked"), "true");
  assert.ok(body.getByText("Secure payment by PayFast. Cancel anytime."));
});

test("the Pay button shows the view model's amount, and a new quote (plan 2 with the switch on) updates it", async () => {
  const { body, show, pay } = await draw(fixture);
  assert.equal(pay().textContent, "Pay R300");
  show(
    vmWith({
      planName: "Website, daily posts and a rebrand with posting",
      todayPeriod: "5 to 25 December",
      todayAmount: "R1,400",
      thenAmount: "R2,000",
    }),
  );
  assert.equal(pay().textContent, "Pay R1,400");
  assert.ok(body.getByText("Today, for 5 to 25 December"));
  assert.ok(body.getByText("R2,000"));
  assert.equal(body.queryByRole("button", { name: "Pay R300" }), null);
});

test("Pay is disabled while the terms are unticked, and nothing is posted by a click on it", async () => {
  const { pay, terms, fireEvent, paid } = await draw(fixture);
  assert.equal(pay().getAttribute("aria-disabled"), null);
  fireEvent.click(terms());
  assert.equal(terms().getAttribute("aria-checked"), "false");
  assert.equal(pay().getAttribute("aria-disabled"), "true");
  fireEvent.click(pay());
  assert.deepEqual(posted, []);
  assert.deepEqual(paid, []);
  fireEvent.click(terms());
  assert.equal(pay().getAttribute("aria-disabled"), null);
});

test("the WhatsApp tick is the owner's choice: off, Pay still works and says so", async () => {
  const { pay, whatsapp, fireEvent, paid } = await draw(fixture);
  fireEvent.click(whatsapp());
  assert.equal(pay().getAttribute("aria-disabled"), null);
  fireEvent.click(pay());
  assert.deepEqual(paid, [
    { method: "card", termsAccepted: true, whatsapp: false },
  ]);
});

test("a way to pay that is not in the view model is not drawn", async () => {
  const { body } = await draw(vmWith({ methods: ["card"] }));
  assert.ok(body.getByRole("button", { name: /^Bank card/ }));
  assert.equal(body.queryByRole("button", { name: /^Debit order/ }), null);
  assert.equal(body.queryByText("From your bank account each month"), null);
});

test("only debit order on: it is the one drawn, and a card the view model picked is not kept", async () => {
  const { body, pay, fireEvent, paid } = await draw(
    vmWith({ methods: ["debit_order"], method: "card" }),
  );
  assert.equal(body.queryByRole("button", { name: /^Bank card/ }), null);
  assert.equal(
    body
      .getByRole("button", { name: /^Debit order/ })
      .getAttribute("aria-pressed"),
    "false",
  );
  assert.equal(pay().getAttribute("aria-disabled"), "true");
  fireEvent.click(pay());
  assert.deepEqual(posted, []);
  fireEvent.click(body.getByRole("button", { name: /^Debit order/ }));
  fireEvent.click(pay());
  assert.deepEqual(paid, [
    { method: "debit_order", termsAccepted: true, whatsapp: true },
  ]);
});

test("no way picked: Pay is disabled until one is, and the ticks still work", async () => {
  const { body, pay, terms, fireEvent, changed } = await draw(
    vmWith({ method: null }),
  );
  assert.equal(pay().getAttribute("aria-disabled"), "true");
  fireEvent.click(terms());
  assert.deepEqual(changed.at(-1), {
    method: null,
    termsAccepted: false,
    whatsapp: true,
  });
  fireEvent.click(terms());
  fireEvent.click(body.getByRole("button", { name: /^Debit order/ }));
  assert.deepEqual(changed.at(-1), {
    method: "debit_order",
    termsAccepted: true,
    whatsapp: true,
  });
  assert.equal(pay().getAttribute("aria-disabled"), null);
});

test("choosing a way to pay and the ticks tell the host with all three picks", async () => {
  const { body, whatsapp, fireEvent, changed } = await draw(fixture);
  fireEvent.click(body.getByRole("button", { name: /^Debit order/ }));
  fireEvent.click(whatsapp());
  assert.deepEqual(changed, [
    { method: "debit_order", termsAccepted: true, whatsapp: true },
    { method: "debit_order", termsAccepted: true, whatsapp: false },
  ]);
  assert.deepEqual(
    ["Bank card", "Debit order"].map((name) =>
      body
        .getByRole("button", { name: new RegExp(`^${name}`) })
        .getAttribute("aria-pressed"),
    ),
    ["false", "true"],
  );
});

test("a new view model replaces what the owner picked and ticked, and the same one keeps it (nothing is seeded once)", async () => {
  const { body, show, terms, whatsapp, fireEvent } = await draw(fixture);
  fireEvent.click(body.getByRole("button", { name: /^Debit order/ }));
  fireEvent.click(terms());
  show({ ...fixture });
  assert.equal(
    body
      .getByRole("button", { name: /^Debit order/ })
      .getAttribute("aria-pressed"),
    "true",
  );
  assert.equal(terms().getAttribute("aria-checked"), "false");
  // the host says something new (the WhatsApp tick is off now): the view model wins and the owner's picks are dropped
  show(vmWith({ whatsapp: false }));
  assert.equal(
    body
      .getByRole("button", { name: /^Bank card/ })
      .getAttribute("aria-pressed"),
    "true",
  );
  assert.equal(terms().getAttribute("aria-checked"), "true");
  assert.equal(whatsapp().getAttribute("aria-checked"), "false");
});

test("a pick made against an old view model is dropped when the host changes that one thing", async () => {
  const { body, show, terms, fireEvent } = await draw(fixture);
  // the owner presses the way that is already picked, and ticks the terms off and on again
  fireEvent.click(body.getByRole("button", { name: /^Bank card/ }));
  fireEvent.click(terms());
  fireEvent.click(terms());
  assert.equal(body.getByRole("button", { name: /^Bank card/ }).getAttribute("aria-pressed"), "true");
  assert.equal(terms().getAttribute("aria-checked"), "true");
  // the host changes only the way to pay: its word wins, the terms tick is whatever the host says too
  show(vmWith({ method: "debit_order" }));
  assert.equal(body.getByRole("button", { name: /^Debit order/ }).getAttribute("aria-pressed"), "true");
  // the host changes only the terms tick
  fireEvent.click(body.getByRole("button", { name: /^Bank card/ }));
  show(vmWith({ method: "debit_order", termsAccepted: false }));
  assert.equal(terms().getAttribute("aria-checked"), "false");
  assert.equal(body.getByRole("button", { name: /^Debit order/ }).getAttribute("aria-pressed"), "true");
});

test("Pay creates a hidden form with method POST, the view model's action and one hidden input per field in order, then submits it", async () => {
  const { pay, fireEvent } = await draw(fixture);
  fireEvent.click(pay());
  assert.equal(posted.length, 1);
  const form = posted[0] as Posted;
  assert.equal(form.method, "POST");
  assert.equal(form.action, "https://sandbox.payfast.example.test/eng/process");
  assert.equal(form.hidden, true);
  assert.equal(
    form.connected,
    true,
    "the form is in the page when it is submitted",
  );
  assert.deepEqual(
    form.inputs,
    fixture.form.fields.map((field) => ({
      type: "hidden",
      name: field.name,
      value: field.value,
    })),
  );
  assert.deepEqual(
    form.inputs.map((input) => input.name),
    [
      "merchant_id",
      "merchant_key",
      "m_payment_id",
      "amount",
      "item_name",
      "signature",
    ],
  );
  assert.equal(
    document.querySelectorAll("form").length,
    0,
    "no copy of the form is left in the page",
  );
  assert.equal(fetched, 0, "the screen fetched nothing");
});

test("the form follows the view model: new action, new fields, and repeated names are kept in order", async () => {
  const { show, pay, fireEvent } = await draw(fixture);
  show(
    vmWith({
      form: {
        action: "https://pay.example.test/process",
        fields: [
          { name: "b", value: "2" },
          { name: "a", value: "1" },
          { name: "a", value: "3" },
        ],
      },
    }),
  );
  fireEvent.click(pay());
  assert.equal(posted[0]?.action, "https://pay.example.test/process");
  assert.deepEqual(
    posted[0]?.inputs.map((input) => `${input.name}=${input.value}`),
    ["b=2", "a=1", "a=3"],
  );
});

test("onPay is called once, with what is on screen, before the form is posted", async () => {
  const { pay, fireEvent, paid, body } = await draw(fixture);
  fireEvent.click(body.getByRole("button", { name: /^Debit order/ }));
  fireEvent.click(pay());
  assert.deepEqual(paid, [
    { method: "debit_order", termsAccepted: true, whatsapp: true },
  ]);
  assert.deepEqual(order, ["onPay", "submit"]);
});

test("while paying, Pay is busy and posts nothing", async () => {
  const { pay, fireEvent, paid } = await draw(vmWith({ paying: true }));
  assert.equal(pay().getAttribute("aria-busy"), "true");
  fireEvent.click(pay());
  assert.deepEqual(posted, []);
  assert.deepEqual(paid, []);
});

test("the terms link goes to vm.termsHref and a click calls onTerms; the back arrow goes to vm.backHref", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await draw(fixture, {
    onTerms: (event) => {
      seen.push(`terms ${event.type}`);
      event.preventDefault();
    },
    onBack: (event) => {
      seen.push(`back ${event.type}`);
      event.preventDefault();
    },
  });
  const link = body.getByRole("link", { name: "terms and privacy notice" });
  assert.equal(link.getAttribute("href"), "/terms");
  fireEvent.click(link);
  fireEvent.click(body.getByRole("link", { name: "Back" }));
  assert.deepEqual(seen, ["terms click", "back click"]);
  assert.equal(
    body.getByRole("link", { name: "Back" }).getAttribute("href"),
    "/pay/plans",
  );
});
