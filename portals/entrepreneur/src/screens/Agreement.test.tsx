// entrepreneur/Agreement behaviour: the seven lines come from the view model, "Sign with a WhatsApp code" waits for the
// tick, and a new view model moves the tick. The pixels and the exact copy are checked by
// `pnpm -C portals/entrepreneur test:screens --grep Agreement`; this file checks what a picture cannot.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import type { AgreementVm } from "./Agreement.vm.ts";

const fixture: AgreementVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/entrepreneur/Agreement.json",
    ),
    "utf8",
  ),
);
const vmWith = (patch: Partial<AgreementVm>): AgreementVm => ({
  ...fixture,
  ...patch,
});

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

type Calls = { agree: boolean[]; sign: number; read: number };

async function draw(vm: AgreementVm) {
  const { createElement } = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const { AgreementScreen } = await import("./Agreement.tsx");
  const calls: Calls = { agree: [], sign: 0, read: 0 };
  const props = {
    onAgreeChange: (agreed: boolean) => calls.agree.push(agreed),
    onSign: () => {
      calls.sign += 1;
    },
    onReadFull: (event: { preventDefault(): void }) => {
      calls.read += 1;
      event.preventDefault();
    },
  };
  const view = render(createElement(AgreementScreen, { vm, ...props }));
  const show = (next: AgreementVm) =>
    view.rerender(createElement(AgreementScreen, { vm: next, ...props }));
  return { ...view, show, calls, fireEvent, body: within(document.body) };
}

test("the lines render from the view model, in order, and nothing else is invented", async () => {
  const { body, show } = await draw(fixture);
  const items = body.getAllByRole("listitem").map((li) => li.textContent);
  assert.equal(items.length, 7);
  assert.deepEqual(items, fixture.lines);
  show(vmWith({ lines: ["One new line.", "Another one."] }));
  assert.deepEqual(
    body.getAllByRole("listitem").map((li) => li.textContent),
    ["One new line.", "Another one."],
  );
});

test("Sign with a WhatsApp code is disabled until the tick is on, and does nothing while it is off", async () => {
  const { body, calls, fireEvent } = await draw(vmWith({ agreed: false }));
  const sign = body.getByRole("button", { name: "Sign with a WhatsApp code" });
  assert.equal(sign.getAttribute("aria-disabled"), "true");
  fireEvent.click(sign);
  assert.equal(
    calls.sign,
    0,
    "a click on a disabled Sign must not reach the app",
  );
  const box = body.getByRole("checkbox", {
    name: "I have read this and I agree",
  });
  assert.equal(box.getAttribute("aria-checked"), "false");

  fireEvent.click(box);
  assert.deepEqual(calls.agree, [true]);
  assert.equal(body.getByRole("checkbox").getAttribute("aria-checked"), "true");
  assert.equal(
    body
      .getByRole("button", { name: "Sign with a WhatsApp code" })
      .getAttribute("aria-disabled"),
    null,
  );

  fireEvent.click(
    body.getByRole("button", { name: "Sign with a WhatsApp code" }),
  );
  assert.equal(calls.sign, 1);
});

test("taking the tick off disables Sign again", async () => {
  const { body, calls, fireEvent } = await draw(vmWith({ agreed: true }));
  assert.equal(
    body
      .getByRole("button", { name: "Sign with a WhatsApp code" })
      .getAttribute("aria-disabled"),
    null,
  );
  fireEvent.click(body.getByRole("checkbox"));
  assert.deepEqual(calls.agree, [false]);
  assert.equal(
    body
      .getByRole("button", { name: "Sign with a WhatsApp code" })
      .getAttribute("aria-disabled"),
    "true",
  );
  fireEvent.click(
    body.getByRole("button", { name: "Sign with a WhatsApp code" }),
  );
  assert.equal(calls.sign, 0);
});

test("a tap on the words ticks the box", async () => {
  const { body, calls, fireEvent } = await draw(vmWith({ agreed: false }));
  fireEvent.click(body.getByText("I have read this and I agree"));
  assert.deepEqual(calls.agree, [true]);
});

test("a new view model moves the tick (it is not seeded once)", async () => {
  const { body, show } = await draw(vmWith({ agreed: false }));
  assert.equal(
    body.getByRole("checkbox").getAttribute("aria-checked"),
    "false",
  );
  show(vmWith({ agreed: true }));
  assert.equal(body.getByRole("checkbox").getAttribute("aria-checked"), "true");
  assert.equal(
    body
      .getByRole("button", { name: "Sign with a WhatsApp code" })
      .getAttribute("aria-disabled"),
    null,
  );
  show(vmWith({ agreed: false }));
  assert.equal(
    body.getByRole("checkbox").getAttribute("aria-checked"),
    "false",
  );
});

test("Read the full agreement is a link to the full text and reports the click", async () => {
  const { body, calls, fireEvent } = await draw(fixture);
  const link = body.getByRole("link", { name: "Read the full agreement" });
  assert.equal(link.getAttribute("href"), "/agreement/full");
  fireEvent.click(link);
  assert.equal(calls.read, 1);
});

test("the person's name is in the top bar, from the view model", async () => {
  const { body, show } = await draw(fixture);
  assert.ok(body.getByText("Nandi P."));
  show(vmWith({ name: "Thabo M." }));
  assert.ok(body.getByText("Thabo M."));
  assert.equal(body.queryByText("Nandi P."), null);
});
