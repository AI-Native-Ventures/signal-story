// entrepreneur/Trial behaviour: "3 of 5" and its bar, only the waiting trial calls (the server may also send other waiting
// businesses), "N waiting" from the rows, and no tabs. Pixels and exact copy: `pnpm -C portals/entrepreneur test:screens --grep Trial`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import {
  type TrialVm,
  type TrialWaitingResponse,
  trialVm,
} from "./Trial.vm.ts";

const fixture: TrialVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/entrepreneur/Trial.json",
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

async function draw(vm: TrialVm) {
  const { createElement } = await import("react");
  const { render, within } = await import("@testing-library/react");
  const { TrialScreen } = await import("./Trial.tsx");
  render(createElement(TrialScreen, { vm }));
  return { body: within(document.body) };
}

const waiting = (id: string, trial: boolean): TrialWaitingResponse => ({
  id,
  business: id.toUpperCase(),
  place: "Soweto",
  waitingMinutes: 90,
  reason: "offer_ignored",
  earn: { kind: "up_to", amount: 10000 },
  trial,
});

test("it shows 3 of 5 with the bar at 3 of 5 and the note", async () => {
  const { body } = await draw(fixture);
  assert.ok(body.getByText("Trial calls"));
  assert.ok(body.getByText("3 of 5"));
  const bar = body.getByRole("progressbar");
  assert.equal(bar.getAttribute("aria-label"), "Trial calls: 3 of 5");
  assert.equal(bar.getAttribute("aria-valuenow"), "3");
  assert.equal(bar.getAttribute("aria-valuemax"), "5");
  assert.ok(
    body.getByText("We check how these go. After 5 you get your full list."),
  );
});

test("the two waiting trial calls show, with 2 waiting and no tabs", async () => {
  const { body } = await draw(fixture);
  assert.ok(body.getByText("Mfura Upholstery"));
  assert.ok(body.getByText("Zama Hair Studio"));
  assert.ok(body.getByText("2 waiting"));
  assert.equal(body.queryByRole("link", { name: /^To call/ }), null);
  assert.ok(body.getByText("Nandi P."));
});

test("trialVm keeps only the trial calls, in the server's order", () => {
  const vm = trialVm("Nandi P.", {
    made: 3,
    total: 5,
    waiting: [waiting("a", true), waiting("x", false), waiting("b", true)],
  });
  assert.deepEqual(
    vm.rows.map((r) => r.id),
    ["a", "b"],
  );
  assert.equal(vm.made, 3);
  assert.equal(vm.total, 5);
});

test("a trial call that is not waiting any more leaves the count at the rows that are", async () => {
  const { body } = await draw({ ...fixture, rows: fixture.rows.slice(0, 1) });
  assert.ok(body.getByText("1 waiting"));
});
