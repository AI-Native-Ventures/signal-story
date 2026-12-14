// client/Plans behaviour: the plan and the posting extra are picked by the owner and sent with Continue, both follow a new
// view model instead of being kept from the first one, prices and the "Everything in the ... plan" line come from the view
// model, and a plan that is not on offer is never sent. The pixels and exact copy are checked by
// `pnpm -C portals/client test:screens` (visual entry client/Plans).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import type { PlanChoice, PlansVm } from "./Plans.vm.ts";

const fixture: PlansVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/client/Plans.json",
    ),
    "utf8",
  ),
);
const vmWith = (patch: Partial<PlansVm>): PlansVm => ({ ...fixture, ...patch });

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

const PLAN1 = /^Website and 3 posts a week/;
const PLAN2 = /^Website, daily posts and a rebrand/;
const POSTING = /^Too busy\? We post for you/;

async function draw(
  vm: PlansVm,
  onBack?: (event: { type: string; preventDefault(): void }) => void,
) {
  const { createElement } = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const { PlansScreen } = await import("./Plans.tsx");
  const sent: PlanChoice[] = [];
  const onContinue = (choice: PlanChoice) => sent.push(choice);
  const view = render(createElement(PlansScreen, { vm, onContinue, onBack }));
  // `show` hands the same screen a new view model, as the app does when the data changes.
  const show = (next: PlansVm) =>
    view.rerender(createElement(PlansScreen, { vm: next, onContinue, onBack }));
  const body = within(document.body);
  const pressed = () =>
    [PLAN1, PLAN2, POSTING].map((name) =>
      body.getByRole("button", { name }).getAttribute("aria-pressed"),
    );
  const next = () => body.getByRole("button", { name: "Continue" });
  return { ...view, show, sent, fireEvent, body, pressed, next };
}

test("two plan cards with their prices and what is in them, and the posting extra with its price", async () => {
  const { body, pressed } = await draw(fixture);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Pick your plan",
  );
  const plan1 = body.getByRole("button", { name: PLAN1 });
  assert.ok(plan1.textContent?.includes("R500"));
  assert.ok(plan1.textContent?.includes("a month"));
  assert.deepEqual(
    [...plan1.querySelectorAll("li")].map((li) => li.textContent),
    [
      "Your new website, kept online",
      "3 posts a week, ready to post",
      "Small changes any time",
    ],
  );
  const plan2 = body.getByRole("button", { name: PLAN2 });
  assert.ok(plan2.textContent?.includes("R1,500"));
  assert.deepEqual(
    [...plan2.querySelectorAll("li")].map((li) => li.textContent),
    [
      "Everything in the R500 plan",
      "A post every day",
      "New logo and brand look",
    ],
  );
  assert.ok(
    body
      .getByRole("button", { name: POSTING })
      .textContent?.includes("R500 a month more"),
  );
  assert.deepEqual(pressed(), ["true", "false", "false"]);
  assert.ok(body.getByText("No setup fee. Cancel anytime."));
});

test("Continue sends the plan and the extra as they are on screen: plan 1 with no extra to begin with", async () => {
  const { next, fireEvent, sent } = await draw(fixture);
  fireEvent.click(next());
  assert.deepEqual(sent, [{ plan: "plan1", posting: false }]);
});

test("choosing plan 2 with the switch on is what Continue sends", async () => {
  const { body, next, fireEvent, sent, pressed } = await draw(fixture);
  fireEvent.click(body.getByRole("button", { name: PLAN2 }));
  fireEvent.click(body.getByRole("button", { name: POSTING }));
  assert.deepEqual(pressed(), ["false", "true", "true"]);
  fireEvent.click(next());
  assert.deepEqual(sent, [{ plan: "plan2", posting: true }]);
});

test("picking one plan takes the other off, picking the picked plan keeps it, and the extra switches off again", async () => {
  const { body, fireEvent, pressed, next, sent } = await draw(fixture);
  fireEvent.click(body.getByRole("button", { name: PLAN1 }));
  assert.deepEqual(pressed(), ["true", "false", "false"]);
  fireEvent.click(body.getByRole("button", { name: POSTING }));
  fireEvent.click(body.getByRole("button", { name: POSTING }));
  assert.deepEqual(pressed(), ["true", "false", "false"]);
  fireEvent.click(next());
  assert.deepEqual(sent, [{ plan: "plan1", posting: false }]);
});

test("a new view model replaces what the owner picked, and the same one keeps it (nothing is seeded once)", async () => {
  const { body, show, fireEvent, pressed } = await draw(fixture);
  fireEvent.click(body.getByRole("button", { name: PLAN2 }));
  fireEvent.click(body.getByRole("button", { name: POSTING }));
  show({ ...fixture });
  assert.deepEqual(pressed(), ["false", "true", "true"]);
  // the host now says plan 2 and no extra: the plan is the host's, and the owner's extra is still theirs (the host did not touch it)
  show(vmWith({ plan: "plan2" }));
  assert.deepEqual(pressed(), ["false", "true", "true"]);
  // the owner goes back to plan 1: that holds for the same view model
  fireEvent.click(body.getByRole("button", { name: PLAN1 }));
  show(vmWith({ plan: "plan2" }));
  assert.deepEqual(pressed(), ["true", "false", "true"]);
  // the host says plan 1 and the extra on: its words replace both
  show(vmWith({ plan: "plan1", withPosting: true }));
  assert.deepEqual(pressed(), ["true", "false", "true"]);
  fireEvent.click(body.getByRole("button", { name: POSTING }));
  assert.deepEqual(pressed(), ["true", "false", "false"]);
  show(vmWith({ plan: "plan1", withPosting: false }));
  assert.deepEqual(pressed(), ["true", "false", "false"]);
});

test("a pick made against an old view model is dropped when the host changes the plan or the extra", async () => {
  const { body, show, fireEvent, pressed } = await draw(fixture);
  // the owner presses the plan that is already picked, and presses the extra on and off again
  fireEvent.click(body.getByRole("button", { name: PLAN1 }));
  fireEvent.click(body.getByRole("button", { name: POSTING }));
  fireEvent.click(body.getByRole("button", { name: POSTING }));
  assert.deepEqual(pressed(), ["true", "false", "false"]);
  // the host now says plan 2 with the extra on: nothing the owner did earlier may hide that
  show(vmWith({ plan: "plan2", withPosting: true }));
  assert.deepEqual(pressed(), ["false", "true", "true"]);
});

test("a pick for a plan the host then stops offering is dropped, and the view model's plan is used", async () => {
  const { body, show, fireEvent, next, sent } = await draw(fixture);
  fireEvent.click(body.getByRole("button", { name: PLAN2 }));
  show(vmWith({ plans: [{ id: "plan1", price: "R500" }] }));
  assert.equal(body.queryByRole("button", { name: PLAN2 }), null);
  assert.equal(
    body.getByRole("button", { name: PLAN1 }).getAttribute("aria-pressed"),
    "true",
  );
  fireEvent.click(next());
  assert.deepEqual(sent, [{ plan: "plan1", posting: false }]);
});

test("prices come from the view model: both plans, the extra, and the plan the second one is measured against", async () => {
  const { body } = await draw(
    vmWith({
      plans: [
        { id: "plan1", price: "R450" },
        { id: "plan2", price: "R1,200" },
      ],
      postingPrice: "R300",
    }),
  );
  assert.ok(
    body.getByRole("button", { name: PLAN1 }).textContent?.includes("R450"),
  );
  assert.ok(
    body.getByRole("button", { name: PLAN2 }).textContent?.includes("R1,200"),
  );
  assert.ok(body.getByText("Everything in the R450 plan"));
  assert.ok(
    body
      .getByRole("button", { name: POSTING })
      .textContent?.includes("R300 a month more"),
  );
});

test("a plan that is not on offer is never picked, so Continue is disabled and sends nothing", async () => {
  const { body, next, fireEvent, sent } = await draw(
    vmWith({ plans: [{ id: "plan1", price: "R500" }], plan: "plan2" }),
  );
  assert.equal(body.queryByRole("button", { name: PLAN2 }), null);
  assert.equal(
    body.getByRole("button", { name: PLAN1 }).getAttribute("aria-pressed"),
    "false",
  );
  assert.equal(next().getAttribute("aria-disabled"), "true");
  fireEvent.click(next());
  assert.deepEqual(sent, []);
  // picking the plan that is on offer makes Continue work
  fireEvent.click(body.getByRole("button", { name: PLAN1 }));
  fireEvent.click(next());
  assert.deepEqual(sent, [{ plan: "plan1", posting: false }]);
});

test("while continuing, Continue is busy and does not send again", async () => {
  const { next, fireEvent, sent } = await draw(vmWith({ continuing: true }));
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
  assert.equal(arrow.getAttribute("href"), "/preview");
  fireEvent.click(arrow);
  assert.deepEqual(seen, ["click"]);
});
