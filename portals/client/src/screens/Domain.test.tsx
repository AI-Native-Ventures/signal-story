// client/Domain behaviour: the address field is only there for the first two choices, Continue waits for a choice (and an
// address where one is needed) and sends exactly what is on screen, and picks follow a new view model instead of being kept
// from the first one. The pixels and exact copy are checked by `pnpm -C portals/client test:screens` (visual entry client/Domain).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import type { DomainRequest, DomainVm } from "./Domain.vm.ts";

const fixture: DomainVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/client/Domain.json",
    ),
    "utf8",
  ),
);
const vmWith = (patch: Partial<DomainVm>): DomainVm => ({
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

const HAS_LOGIN = /^Yes, and I can log in/;
const NO_LOGIN = /^Yes, but I can't log in/;
const NEED_ONE = /^No, I need one/;
const NOT_SURE = /^I'm not sure/;
const ALL = [HAS_LOGIN, NO_LOGIN, NEED_ONE, NOT_SURE];

async function draw(
  vm: DomainVm,
  onBack?: (event: { type: string; preventDefault(): void }) => void,
) {
  const { createElement } = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const { DomainScreen } = await import("./Domain.tsx");
  const sent: DomainRequest[] = [];
  const onContinue = (request: DomainRequest) => sent.push(request);
  const view = render(createElement(DomainScreen, { vm, onContinue, onBack }));
  const show = (next: DomainVm) =>
    view.rerender(
      createElement(DomainScreen, { vm: next, onContinue, onBack }),
    );
  const body = within(document.body);
  const pressed = () =>
    ALL.map((name) =>
      body.getByRole("button", { name }).getAttribute("aria-pressed"),
    );
  const pick = (name: RegExp) =>
    fireEvent.click(body.getByRole("button", { name }));
  const next = () => body.getByRole("button", { name: "Continue" });
  const field = () => body.queryByRole("textbox") as HTMLInputElement | null;
  const type = (value: string) => {
    const input = field();
    assert.ok(input, "the address field is on screen");
    fireEvent.change(input, { target: { value } });
  };
  return {
    ...view,
    show,
    sent,
    fireEvent,
    body,
    pressed,
    pick,
    next,
    field,
    type,
  };
}

test("the four cards, the first picked, the price note, and no address field yet (as the board draws it)", async () => {
  const { body, pressed, field } = await draw(fixture);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Do you already have a website address?",
  );
  assert.ok(body.getByText("Something like kasicoals.co.za"));
  assert.deepEqual(pressed(), ["true", "false", "false", "false"]);
  assert.equal(field(), null);
  assert.ok(
    body.getByText(
      "A new address costs [PRICE] a year. You pay for it and it is always yours.",
    ),
  );
});

test("the price comes from the view model", async () => {
  const { body } = await draw(vmWith({ price: "R180" }));
  assert.ok(
    body.getByText(
      "A new address costs R180 a year. You pay for it and it is always yours.",
    ),
  );
});

test("the address field shows for the first two choices only", async () => {
  const { pick, field } = await draw(vmWith({ choice: null }));
  assert.equal(field(), null);
  pick(HAS_LOGIN);
  assert.ok(field());
  pick(NO_LOGIN);
  assert.ok(field());
  pick(NEED_ONE);
  assert.equal(field(), null);
  pick(NOT_SURE);
  assert.equal(field(), null);
  pick(HAS_LOGIN);
  assert.ok(field());
});

test("Continue is disabled with no choice, and a click on it sends nothing", async () => {
  const { next, fireEvent, sent } = await draw(vmWith({ choice: null }));
  assert.equal(next().getAttribute("aria-disabled"), "true");
  fireEvent.click(next());
  assert.deepEqual(sent, []);
});

test("for the first two choices Continue waits for an address, and an address of only spaces does not count", async () => {
  const { pick, next, type, fireEvent, sent } = await draw(
    vmWith({ choice: null }),
  );
  pick(HAS_LOGIN);
  assert.equal(next().getAttribute("aria-disabled"), "true");
  fireEvent.click(next());
  type("   ");
  assert.equal(next().getAttribute("aria-disabled"), "true");
  fireEvent.click(next());
  assert.deepEqual(sent, []);
  type("  kasicoals.co.za ");
  assert.equal(next().getAttribute("aria-disabled"), null);
  fireEvent.click(next());
  assert.deepEqual(sent, [{ choice: "has_login", address: "kasicoals.co.za" }]);
});

test("the board's own state (first card, no address asked yet): Continue looks ready but does not send until the address is there", async () => {
  const { next, fireEvent, sent, pick, type, field } = await draw(fixture);
  assert.equal(field(), null);
  assert.equal(next().getAttribute("aria-disabled"), "true");
  fireEvent.click(next());
  assert.deepEqual(sent, []);
  // picking the picked card asks for the address
  pick(HAS_LOGIN);
  assert.ok(field());
  type("kasicoals.co.za");
  fireEvent.click(next());
  assert.deepEqual(sent, [{ choice: "has_login", address: "kasicoals.co.za" }]);
});

test("the last two choices send with no address, even when one was typed before", async () => {
  const { pick, next, type, fireEvent, sent } = await draw(
    vmWith({ choice: null }),
  );
  pick(NO_LOGIN);
  type("kasicoals.co.za");
  pick(NEED_ONE);
  assert.equal(next().getAttribute("aria-disabled"), null);
  fireEvent.click(next());
  pick(NOT_SURE);
  fireEvent.click(next());
  assert.deepEqual(sent, [
    { choice: "need_one", address: null },
    { choice: "not_sure", address: null },
  ]);
});

test("what was typed is kept when the owner moves between the first two choices", async () => {
  const { pick, field, type, fireEvent, next, sent } = await draw(
    vmWith({ choice: null }),
  );
  pick(HAS_LOGIN);
  type("kasicoals.co.za");
  pick(NO_LOGIN);
  assert.equal(field()?.value, "kasicoals.co.za");
  fireEvent.click(next());
  assert.deepEqual(sent, [{ choice: "no_login", address: "kasicoals.co.za" }]);
});

test("picking is a choice between cards: picking the picked card keeps it", async () => {
  const { pick, pressed } = await draw(vmWith({ choice: "need_one" }));
  pick(NEED_ONE);
  assert.deepEqual(pressed(), ["false", "false", "true", "false"]);
  pick(NOT_SURE);
  assert.deepEqual(pressed(), ["false", "false", "false", "true"]);
});

test("a host that sends an address opens the field with it", async () => {
  const { field, next, fireEvent, sent } = await draw(
    vmWith({ choice: "no_login", address: "kasicoals.co.za" }),
  );
  assert.equal(field()?.value, "kasicoals.co.za");
  fireEvent.click(next());
  assert.deepEqual(sent, [{ choice: "no_login", address: "kasicoals.co.za" }]);
});

test("a new view model replaces what the owner picked and typed, and the same one keeps it (nothing is seeded once)", async () => {
  const { show, pick, type, field, pressed } = await draw(
    vmWith({ choice: "has_login", address: "" }),
  );
  pick(NEED_ONE);
  show(vmWith({ choice: "has_login", address: "" }));
  assert.deepEqual(pressed(), ["false", "false", "true", "false"]);
  pick(HAS_LOGIN);
  type("old.example.test");
  show(vmWith({ choice: "no_login", address: "" }));
  assert.deepEqual(pressed(), ["false", "true", "false", "false"]);
  assert.equal(field()?.value, "");
  show(vmWith({ choice: "no_login", address: "new.example.test" }));
  assert.equal(field()?.value, "new.example.test");
});

test("a pick made against an old view model is dropped when the host changes the choice or the address", async () => {
  const { show, pick, pressed, type, field } = await draw(
    vmWith({ choice: "need_one", address: null }),
  );
  // the owner presses the card that is already picked, then the host says not sure
  pick(NEED_ONE);
  show(vmWith({ choice: "not_sure", address: null }));
  assert.deepEqual(pressed(), ["false", "false", "false", "true"]);
  // the owner types, then the host changes only the address
  show(vmWith({ choice: "has_login", address: "" }));
  type("typed.example.test");
  show(vmWith({ choice: "has_login", address: "host.example.test" }));
  assert.equal(field()?.value, "host.example.test");
});

test("while continuing, Continue is busy and does not send again", async () => {
  const { next, fireEvent, sent } = await draw(
    vmWith({ choice: "need_one", continuing: true }),
  );
  assert.equal(next().getAttribute("aria-busy"), "true");
  fireEvent.click(next());
  assert.deepEqual(sent, []);
});

test("the back arrow is a link to vm.backHref and a click calls onBack once", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await draw(fixture, (event) => {
    seen.push(event.type);
    event.preventDefault();
  });
  const arrow = body.getByRole("link", { name: "Back" });
  assert.equal(arrow.getAttribute("href"), "/paid");
  fireEvent.click(arrow);
  assert.deepEqual(seen, ["click"]);
});
