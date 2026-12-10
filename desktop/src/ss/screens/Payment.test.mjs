// P3-T42: the behaviour the brief pins for the one payment screen (admin/Payment). The board itself is checked pixel for
// pixel by `pnpm -C desktop test:screens --grep admin/Payment`; this file drives the screen in a DOM: the Refund checks,
// the one idempotency key per open form, the loading state, the commission line and the resend button.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixture = JSON.parse(
  readFileSync(
    path.resolve(here, "../../../../ui-refs/fixtures/admin/Payment.json"),
    "utf8",
  ),
);

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

let rtl;
let React;
let PaymentScreen;

before(async () => {
  Object.assign(globalThis, {
    document: dom.window.document,
    HTMLElement: dom.window.HTMLElement,
    IS_REACT_ACT_ENVIRONMENT: true,
    window: dom.window,
  });
  rtl = await import("@testing-library/react");
  React = await import("react");
  ({ PaymentScreen } = await import("./Payment.tsx"));
});

afterEach(() => rtl.cleanup());
after(() => dom.window.close());

const screen = (props = {}, vm = fixture) =>
  rtl.render(React.createElement(PaymentScreen, { vm, ...props }));

const type = (el, value) => rtl.fireEvent.change(el, { target: { value } });
/** A click inside act, so the promises it starts have settled when it returns. */
const click = (el) =>
  rtl.act(async () => {
    rtl.fireEvent.click(el);
  });
const isBlocked = (el) => el.getAttribute("aria-disabled") === "true";
const absent = (found, message) =>
  assert.ok(found === null, message ?? "expected no element");
const deferred = () => {
  let resolve;
  let reject;
  const promise = new Promise((a, b) => {
    resolve = a;
    reject = b;
  });
  return { promise, resolve, reject };
};
const refundButton = (view) => view.getByRole("button", { name: "Refund" });
const amount = (view) => view.getByLabelText("Amount");
const why = (view) => view.getByLabelText("Why");

test("the board's words and amounts are drawn from the model", () => {
  const view = screen();
  assert.ok(view.getByText("R300 from Jabu's Tyres"));
  assert.ok(view.getByText("Paid"));
  assert.ok(view.getByText("First payment, 8 to 25 December"));
  assert.ok(view.getByText("R500 a month"));
  assert.ok(view.getByText("18 of 30 days"));
  assert.ok(view.getByText("Card ending 3317"));
  assert.ok(view.getByText("1482-2291-07"));
  assert.ok(view.getByText("INV-000142"));
  assert.ok(view.getByText("R270"));
  assert.ok(view.getByText("Lerato K., 10%"));
  assert.ok(view.getByText("R30"));
  assert.ok(view.getByText("[FEE]"), "the fee placeholder is kept as it is");
  assert.equal(amount(view).value, "R300", "the amount starts at what is left");
});

test("refund: sends cents, why and both switches with one idempotency key", async () => {
  const sent = [];
  const view = screen({ onRefund: (request) => sent.push(request) });
  type(why(view), "  Client cancelled  ");
  await click(refundButton(view));
  assert.equal(sent.length, 1);
  const { idempotencyKey, ...rest } = sent[0];
  assert.deepEqual(rest, {
    cents: 30000,
    why: "Client cancelled",
    alsoStopPlan: false,
    takeBackCommission: true,
  });
  assert.match(idempotencyKey, /^[0-9a-f-]{36}$/);
});

test("refund: the switches and a part amount are what is sent", async () => {
  const sent = [];
  const view = screen({ onRefund: (request) => sent.push(request) });
  type(amount(view), "R100");
  rtl.fireEvent.click(view.getByRole("switch", { name: "Also stop the plan" }));
  rtl.fireEvent.click(
    view.getByRole("switch", { name: "Take back commission on it" }),
  );
  await click(refundButton(view));
  assert.equal(sent[0].cents, 10000);
  assert.equal(sent[0].alsoStopPlan, true);
  assert.equal(sent[0].takeBackCommission, false);
});

test("refund: an amount over what is left shows the field error and Refund sends nothing", async () => {
  const sent = [];
  const view = screen({ onRefund: (request) => sent.push(request) });
  assert.equal(isBlocked(refundButton(view)), false);
  type(amount(view), "R300.01");
  assert.ok(view.getByText("Only R300 can still be refunded."));
  assert.equal(amount(view).getAttribute("aria-invalid"), "true");
  assert.ok(isBlocked(refundButton(view)));
  await click(refundButton(view));
  assert.equal(sent.length, 0);
  // Back to an amount that fits: the error goes and Refund works again.
  type(amount(view), "R300");
  absent(view.queryByText("Only R300 can still be refunded."));
  assert.equal(isBlocked(refundButton(view)), false);
  await click(refundButton(view));
  assert.equal(sent.length, 1);
});

test("refund: R2,50 is two rand fifty, never R250", async () => {
  const sent = [];
  const view = screen({ onRefund: (request) => sent.push(request) });
  type(amount(view), "R2,50");
  await click(refundButton(view));
  assert.equal(sent[0].cents, 250);
  type(amount(view), "R2,5,0");
  assert.ok(
    isBlocked(refundButton(view)),
    "an amount that is a guess is refused",
  );
});

test("refund: a word, an empty field or R0 blocks Refund", async () => {
  const sent = [];
  const view = screen({ onRefund: (request) => sent.push(request) });
  for (const bad of ["lots", "", "R0", "-5"]) {
    type(amount(view), bad);
    assert.ok(
      view.getByText("Write an amount above R0, for example R300."),
      `error for "${bad}"`,
    );
    assert.ok(isBlocked(refundButton(view)), `blocked for "${bad}"`);
    await click(refundButton(view));
  }
  assert.equal(sent.length, 0);
});

test("refund: a failure keeps the form and the key, the retry sends the same key, success ends the form", async () => {
  const sent = [];
  let fail = true;
  const view = screen({
    onRefund: async (request) => {
      sent.push(request);
      if (fail) throw new Error("PayFast said no");
    },
  });
  const log = console.error;
  console.error = () => {};
  try {
    type(why(view), "Wrong plan");
    await click(refundButton(view));
    assert.ok(view.getByText(/^Refund failed\./), "the failed row shows");
    assert.equal(why(view).value, "Wrong plan", "the form is kept");
    fail = false;
    await click(refundButton(view));
  } finally {
    console.error = log;
  }
  assert.equal(sent.length, 2);
  assert.equal(
    sent[1].idempotencyKey,
    sent[0].idempotencyKey,
    "a retry of the same open form sends the same key",
  );
  assert.deepEqual(
    { ...sent[1], idempotencyKey: 0 },
    { ...sent[0], idempotencyKey: 0 },
  );
  absent(view.queryByText(/^Refund failed\./), "success clears the failure");
  // The form is done: it starts again, and the next refund is a new request with a new key.
  assert.equal(why(view).value, "");
  await click(refundButton(view));
  assert.equal(sent.length, 3);
  assert.notEqual(sent[2].idempotencyKey, sent[0].idempotencyKey);
});

test("refund: a double click sends once and the button shows its loading state until it settles", async () => {
  const sent = [];
  const gate = deferred();
  const view = screen({
    onRefund: (request) => {
      sent.push(request);
      return gate.promise;
    },
  });
  const button = refundButton(view);
  assert.equal(button.getAttribute("aria-busy"), null);
  await click(button);
  await click(button);
  assert.equal(sent.length, 1, "the second click is ignored");
  assert.equal(button.getAttribute("aria-busy"), "true");
  await rtl.act(async () => {
    gate.resolve();
  });
  assert.equal(button.getAttribute("aria-busy"), null);
  assert.equal(sent.length, 1);
});

test("refund: the form follows the model, a new balance starts a new form and a new key", async () => {
  const sent = [];
  const view = screen({ onRefund: (request) => sent.push(request) });
  type(amount(view), "R100");
  type(why(view), "Half");
  // The server says R200 is left (a refund went through elsewhere): the old form is not this payment's any more.
  view.rerender(
    React.createElement(PaymentScreen, {
      vm: { ...fixture, status: "partRefunded", unrefundedCents: 20000 },
      onRefund: (request) => sent.push(request),
    }),
  );
  assert.equal(amount(view).value, "R200");
  assert.equal(why(view).value, "");
  assert.ok(view.getByText("Part refunded"));
  type(amount(view), "R201");
  assert.ok(view.getByText("Only R200 can still be refunded."));
  type(amount(view), "R200");
  await click(refundButton(view));
  assert.equal(sent[0].cents, 20000);
});

test("refund: an equal model rebuilt by the parent keeps what was typed", () => {
  const view = screen();
  type(why(view), "Typing");
  view.rerender(
    React.createElement(PaymentScreen, { vm: structuredClone(fixture) }),
  );
  assert.equal(why(view).value, "Typing");
});

test("commission: the line and the take-back switch are not drawn when the model has none", async () => {
  const sent = [];
  const vm = {
    ...fixture,
    split: { ...fixture.split, commission: null },
  };
  const view = screen({ onRefund: (request) => sent.push(request) }, vm);
  absent(view.queryByText("Lerato K., 10%"));
  absent(view.queryByText("R30"));
  absent(view.queryByRole("switch", { name: "Take back commission on it" }));
  assert.ok(view.getByText("Signal Story keeps"));
  assert.ok(view.getByText("PayFast fee"));
  await click(refundButton(view));
  assert.equal(
    sent[0].takeBackCommission,
    false,
    "nothing to take back is never asked for",
  );
});

test("commission: if the model loses it while the form is open, the switch goes and the take-back is not sent", async () => {
  const sent = [];
  const onRefund = (request) => sent.push(request);
  const view = screen({ onRefund });
  assert.ok(view.getByRole("switch", { name: "Take back commission on it" }));
  view.rerender(
    React.createElement(PaymentScreen, {
      vm: { ...fixture, split: { ...fixture.split, commission: null } },
      onRefund,
    }),
  );
  absent(view.queryByRole("switch", { name: "Take back commission on it" }));
  await click(refundButton(view));
  assert.equal(sent[0].takeBackCommission, false);
});

test("resend: Send the invoice again calls once, shows loading, and a failure is said", async () => {
  let calls = 0;
  const gate = deferred();
  const view = screen({
    onResend: () => {
      calls++;
      return gate.promise;
    },
  });
  const button = view.getByRole("button", { name: "Send the invoice again" });
  await click(button);
  await click(button);
  assert.equal(calls, 1);
  assert.equal(button.getAttribute("aria-busy"), "true");
  const log = console.error;
  console.error = () => {};
  try {
    await rtl.act(async () => {
      gate.reject(new Error("no"));
    });
  } finally {
    console.error = log;
  }
  assert.equal(button.getAttribute("aria-busy"), null);
  assert.ok(view.getByText("The invoice was not sent. Try again."));
});

test("no copy carries an em-dash", () => {
  const view = screen();
  assert.ok(!view.container.textContent.includes(String.fromCharCode(0x2014)));
});
