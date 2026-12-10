// P3-T44 (part 2): the behaviour the brief pins for Settings, Business details (admin/SettingsBiz). The board itself is
// checked pixel for pixel by `pnpm -C desktop test:screens --grep admin/SettingsBiz`; this file drives the screen in a DOM:
// the placeholders that stay as they are, the next-number rule (the server's number_used, said before it is sent), the VAT
// switch and the patch Save sends, keyed by setting key.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixture = JSON.parse(
  readFileSync(
    path.resolve(here, "../../../../ui-refs/fixtures/admin/SettingsBiz.json"),
    "utf8",
  ),
);

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

let rtl;
let React;
let SettingsBizScreen;
let SettingsSaveError;

before(async () => {
  Object.assign(globalThis, {
    document: dom.window.document,
    HTMLElement: dom.window.HTMLElement,
    IS_REACT_ACT_ENVIRONMENT: true,
    window: dom.window,
  });
  rtl = await import("@testing-library/react");
  React = await import("react");
  ({ SettingsBizScreen } = await import("./SettingsBiz.tsx"));
  ({ SettingsSaveError } = await import("./settingsSave.ts"));
});

afterEach(() => rtl.cleanup());
after(() => dom.window.close());

const calm = { ...fixture, unsaved: false };
const screen = (props = {}, vm = calm) =>
  rtl.render(React.createElement(SettingsBizScreen, { vm, ...props }));

const BAR = "You have changes that are not saved.";
const type = (el, value) => rtl.fireEvent.change(el, { target: { value } });
const click = (el) =>
  rtl.act(async () => {
    rtl.fireEvent.click(el);
  });
const isBlocked = (el) => el.getAttribute("aria-disabled") === "true";
const absent = (found, message) =>
  assert.ok(found === null, message ?? "expected no element");
const quietly = async (run) => {
  const log = console.error;
  console.error = () => {};
  try {
    await run();
  } finally {
    console.error = log;
  }
};
const saveButton = (view) =>
  view.getByText("Save changes").closest("button, a");
const invoice = (view) => view.getByLabelText("Next invoice, number");
const credit = (view) => view.getByLabelText("Next credit note, number");
const NUMBER_USED = "That number is already used. The lowest you can use is ";

test("the board's fields: the trading name is filled, the others show their placeholders unchanged", () => {
  const view = screen();
  assert.equal(view.getByLabelText("Trading name").value, "Signal Story");
  for (const [label, placeholder] of [
    ["Registered company", "[COMPANY NAME]"],
    ["Registration number", "[REG NUMBER]"],
    ["Address", "[ADDRESS]"],
    ["Email for billing questions", "[EMAIL]"],
  ]) {
    const field = view.getByLabelText(label);
    assert.equal(field.value, "", `${label} is empty`);
    assert.equal(field.getAttribute("placeholder"), placeholder);
  }
  assert.equal(invoice(view).value, "INV-000143");
  assert.equal(credit(view).value, "CN-000004");
  assert.ok(view.getByText("Invoices say Invoice, with no VAT line"));
  assert.equal(
    view
      .getByRole("switch", { name: /^Registered for VAT/ })
      .getAttribute("aria-checked"),
    "false",
  );
});

test("a next invoice number below the highest issued shows the field error and blocks Save", async () => {
  const saves = [];
  const view = screen({ onSave: (patch) => saves.push(patch) });
  type(invoice(view), "INV-000100");
  assert.ok(view.getByText(`${NUMBER_USED}INV-000143.`));
  assert.equal(invoice(view).getAttribute("aria-invalid"), "true");
  assert.ok(isBlocked(saveButton(view)));
  await click(saveButton(view));
  assert.equal(saves.length, 0);
  // The highest issued is used too: 142 is taken, 143 is the first free one.
  type(invoice(view), "INV-000142");
  assert.ok(view.getByText(`${NUMBER_USED}INV-000143.`));
  type(invoice(view), "INV-000143");
  absent(view.queryByText(`${NUMBER_USED}INV-000143.`));
  absent(view.queryByText(BAR), "the saved number typed again is no edit");
  type(invoice(view), "inv-000200");
  assert.equal(
    isBlocked(saveButton(view)),
    false,
    "the prefix may be typed in lower case",
  );
});

test("a credit note number follows the same rule against its own highest", () => {
  const view = screen();
  type(credit(view), "CN-000003");
  assert.ok(view.getByText(`${NUMBER_USED}CN-000004.`));
  assert.ok(isBlocked(saveButton(view)));
  type(credit(view), "CN-000004");
  absent(view.queryByText(`${NUMBER_USED}CN-000004.`));
});

test("a number that is not written like INV-000143 shows the shape error", () => {
  const view = screen();
  for (const bad of ["143", "INV-143", "INV-0001430", "CN-000150", ""]) {
    type(invoice(view), bad);
    assert.ok(view.getByText("Write it like INV-000143."), `"${bad}"`);
    assert.ok(isBlocked(saveButton(view)));
  }
  type(credit(view), "INV-000150");
  assert.ok(view.getByText("Write it like CN-000004."));
});

test("Save sends the sequence numbers, not the text, and only what changed", async () => {
  const saves = [];
  const view = screen({ onSave: (patch) => saves.push(patch) });
  type(invoice(view), "INV-000150");
  type(credit(view), "CN-000009");
  await click(view.getByText("Save changes"));
  assert.deepEqual(saves, [
    {
      "business.next_invoice_number": 150,
      "business.next_credit_note_number": 9,
    },
  ]);
  absent(view.queryByText(BAR));
});

test("text fields, VAT: each edit sends its own key, trimmed, and the VAT note follows the switch", async () => {
  const saves = [];
  const view = screen({ onSave: (patch) => saves.push(patch) });
  type(view.getByLabelText("Trading name"), "  Signal Story Web  ");
  type(view.getByLabelText("Registered company"), "Example Trading Pty Ltd");
  type(view.getByLabelText("Registration number"), "2020/123456/07");
  type(view.getByLabelText("Address"), "1 Example Street, Johannesburg");
  type(
    view.getByLabelText("Email for billing questions"),
    "billing@example.test",
  );
  const vat = view.getByRole("switch", { name: /^Registered for VAT/ });
  rtl.fireEvent.click(vat);
  assert.equal(vat.getAttribute("aria-checked"), "true");
  assert.ok(view.getByText("Invoices say Tax invoice, with a VAT line"));
  absent(view.queryByText("Invoices say Invoice, with no VAT line"));
  await click(view.getByText("Save changes"));
  assert.deepEqual(saves, [
    {
      "business.trading_name": "Signal Story Web",
      "business.company": "Example Trading Pty Ltd",
      "business.number": "2020/123456/07",
      "business.address": "1 Example Street, Johannesburg",
      "business.email": "billing@example.test",
      "business.vat": true,
    },
  ]);
});

test("a cleared trading name and a bad email show their errors and block Save; an empty email is fine", () => {
  const view = screen();
  type(view.getByLabelText("Trading name"), "   ");
  assert.ok(view.getByText("Write the name clients see on invoices."));
  assert.ok(isBlocked(saveButton(view)));
  type(view.getByLabelText("Trading name"), "Signal Story");
  type(view.getByLabelText("Email for billing questions"), "billing");
  assert.ok(
    view.getByText("Write an email address, for example billing@example.test."),
  );
  assert.ok(isBlocked(saveButton(view)));
  type(view.getByLabelText("Email for billing questions"), "x@example.test");
  assert.equal(isBlocked(saveButton(view)), false);
  type(view.getByLabelText("Email for billing questions"), "");
  absent(
    view.queryByText(
      "Write an email address, for example billing@example.test.",
    ),
  );
  absent(view.queryByText(BAR), "an empty email is the saved value");
});

test("Undo restores every field and hides the bar", () => {
  let undos = 0;
  const view = screen({ onUndo: () => undos++ });
  type(view.getByLabelText("Address"), "Somewhere");
  type(invoice(view), "INV-000150");
  rtl.fireEvent.click(
    view.getByRole("switch", { name: /^Registered for VAT/ }),
  );
  assert.ok(view.getByText(BAR));
  rtl.fireEvent.click(view.getByText("Undo"));
  assert.equal(undos, 1);
  assert.equal(view.getByLabelText("Address").value, "");
  assert.equal(invoice(view).value, "INV-000143");
  assert.equal(
    view
      .getByRole("switch", { name: /^Registered for VAT/ })
      .getAttribute("aria-checked"),
    "false",
  );
  absent(view.queryByText(BAR));
});

test("the board state shows the bar on first paint, and Save with nothing changed sends nothing", async () => {
  const saves = [];
  const view = screen({ onSave: (patch) => saves.push(patch) }, fixture);
  assert.ok(view.getByText(BAR));
  await click(view.getByText("Save changes"));
  assert.deepEqual(saves, []);
  absent(view.queryByText(BAR));
});

test("the server's number_used shows under the field, a 403 shows the banner, anything else the generic line", async () => {
  const used = screen({
    onSave: async () => {
      throw new SettingsSaveError({
        "business.next_invoice_number":
          "Invoice INV-000150 was already issued.",
      });
    },
  });
  type(invoice(used), "INV-000150");
  await quietly(() => click(used.getByText("Save changes")));
  assert.ok(used.getByText("Invoice INV-000150 was already issued."));
  assert.equal(invoice(used).value, "INV-000150", "the edit stays");
  type(invoice(used), "INV-000151");
  absent(used.queryByText("Invoice INV-000150 was already issued."));
  used.unmount();

  const forbidden = screen({
    onSave: async () => {
      throw Object.assign(new Error("forbidden"), { status: 403 });
    },
  });
  type(forbidden.getByLabelText("Address"), "Somewhere");
  await quietly(() => click(forbidden.getByText("Save changes")));
  assert.ok(forbidden.getByText("Your role cannot change business details."));
  absent(forbidden.queryByText("Your changes were not saved. Try again."));
  forbidden.unmount();

  const broken = screen({
    onSave: async () => {
      throw new Error("network");
    },
  });
  type(broken.getByLabelText("Address"), "Somewhere");
  await quietly(() => click(broken.getByText("Save changes")));
  assert.ok(broken.getByText("Your changes were not saved. Try again."));
});

test("draft follows the saved settings: a new highest issued number re-checks the field and keeps the edit", () => {
  const view = screen();
  type(view.getByLabelText("Address"), "Somewhere");
  type(invoice(view), "INV-000145");
  absent(view.queryByText(`${NUMBER_USED}INV-000147.`));
  // Two invoices go out while the page is open: the number typed is now taken.
  view.rerender(
    React.createElement(SettingsBizScreen, {
      vm: { ...calm, highestInvoiceIssued: 146, needsCount: 8 },
    }),
  );
  assert.equal(view.getByLabelText("Address").value, "Somewhere");
  assert.ok(view.getByText(`${NUMBER_USED}INV-000147.`));
  assert.ok(isBlocked(saveButton(view)));
});

test("an invoice issued while the page is open does not replace what was typed", () => {
  const view = screen();
  type(view.getByLabelText("Address"), "12 Long Street");
  assert.ok(view.getByText(BAR));
  // Invoice 143 goes out: the model's next number is now 144.
  view.rerender(
    React.createElement(SettingsBizScreen, {
      vm: { ...calm, nextInvoiceNumber: 144, highestInvoiceIssued: 143 },
    }),
  );
  assert.equal(view.getByLabelText("Address").value, "12 Long Street");
  assert.ok(view.getByText(BAR), "the bar stays");
  assert.equal(
    invoice(view).value,
    "INV-000144",
    "an untouched number follows the model",
  );
});

test("a number the person typed stays when the model moves, and says so when it is taken", () => {
  const view = screen();
  type(invoice(view), "INV-000150");
  view.rerender(
    React.createElement(SettingsBizScreen, {
      vm: { ...calm, nextInvoiceNumber: 144, highestInvoiceIssued: 143 },
    }),
  );
  assert.equal(invoice(view).value, "INV-000150");
  absent(view.queryByText(`${NUMBER_USED}INV-000144.`));
  view.rerender(
    React.createElement(SettingsBizScreen, {
      vm: { ...calm, nextInvoiceNumber: 151, highestInvoiceIssued: 150 },
    }),
  );
  assert.equal(invoice(view).value, "INV-000150");
  assert.ok(view.getByText(`${NUMBER_USED}INV-000151.`));
  assert.ok(isBlocked(saveButton(view)));
});

test("typing the number the model already has is not a change", () => {
  const view = screen();
  type(invoice(view), "INV-000143");
  absent(view.queryByText(BAR));
});

test("no copy carries an em-dash", () => {
  const view = screen();
  assert.ok(!view.container.textContent.includes(String.fromCharCode(0x2014)));
});
