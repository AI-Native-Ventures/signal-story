// entrepreneur/Paused behaviour: the paused message, "0 waiting", no tabs, and "I am back" asks the app once.
// Pixels and exact copy: `pnpm -C portals/entrepreneur test:screens --grep Paused`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import type { PausedVm } from "./Paused.vm.ts";

const fixture: PausedVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/entrepreneur/Paused.json",
    ),
    "utf8",
  ),
);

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

async function draw(vm: PausedVm) {
  const { createElement } = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const { PausedScreen } = await import("./Paused.tsx");
  let back = 0;
  const props = {
    onBack: () => {
      back += 1;
    },
  };
  const view = render(createElement(PausedScreen, { vm, ...props }));
  const show = (next: PausedVm) =>
    view.rerender(createElement(PausedScreen, { vm: next, ...props }));
  return { show, fireEvent, backs: () => back, body: within(document.body) };
}

test("it says the calls are paused, why, and that there are 0 waiting, with no tabs", async () => {
  const { body } = await draw(fixture);
  assert.ok(body.getByText("Your calls are paused"));
  assert.ok(
    body.getByText(
      "You made no calls for 14 days, so we gave them to someone else. Your earnings are paused until you are back.",
    ),
  );
  assert.ok(body.getByText("0 waiting"));
  assert.equal(body.queryByRole("link", { name: /^To call/ }), null);
});

test("the waiting count comes from the view model counts, not a hardcoded zero", async () => {
  const { body } = await draw({
    ...fixture,
    chrome: {
      ...fixture.chrome,
      counts: { ...fixture.chrome.counts, toCall: 3 },
    },
  });
  assert.ok(body.getByText("3 waiting"));
});

test("the days come from the view model", async () => {
  const { body } = await draw({ ...fixture, inactiveDays: 21 });
  assert.ok(body.getByText(/You made no calls for 21 days/));
});

test("I am back asks the app once however often it is tapped", async () => {
  const { body, fireEvent, backs } = await draw(fixture);
  const button = body.getByRole("button", {
    name: "I am back. Give me calls.",
  });
  fireEvent.click(button);
  fireEvent.click(button);
  fireEvent.click(button);
  assert.equal(backs(), 1);
});

test("while the app is sending it, taps do nothing; if it fails she can tap again", async () => {
  const { body, fireEvent, backs, show } = await draw({
    ...fixture,
    submitting: true,
  });
  fireEvent.click(body.getByRole("button", { name: /I am back/ }));
  assert.equal(backs(), 0);
  show({ ...fixture, submitting: false });
  fireEvent.click(body.getByRole("button", { name: /I am back/ }));
  assert.equal(backs(), 1);
});
