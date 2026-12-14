// client/Paid behaviour: while the server has not confirmed the payment the first step is the loading state and nothing says
// we got the money; once it has, the line and the amount are shown and the first step is done. The pixels and exact copy are
// checked by `pnpm -C portals/client test:screens` (visual entry client/Paid).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import type { PaidVm } from "./Paid.vm.ts";

const fixture: PaidVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/client/Paid.json",
    ),
    "utf8",
  ),
);
const vmWith = (patch: Partial<PaidVm>): PaidVm => ({ ...fixture, ...patch });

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

type Clicked = { type: string; preventDefault(): void };

async function draw(
  vm: PaidVm,
  handlers: {
    onSetup?: (event: Clicked) => void;
    onLater?: (event: Clicked) => void;
  } = {},
) {
  const { createElement } = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const { PaidScreen } = await import("./Paid.tsx");
  const view = render(createElement(PaidScreen, { vm, ...handlers }));
  const show = (next: PaidVm) =>
    view.rerender(createElement(PaidScreen, { vm: next, ...handlers }));
  return { ...view, show, fireEvent, body: within(document.body) };
}

const steps = () =>
  [...document.querySelectorAll("ol > li")].map((li) => li.textContent);

test("paid: thank you, the amount from the view model, and the first step done", async () => {
  const { body } = await draw(fixture);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Thank you. You're in.",
  );
  assert.ok(body.getByText("We got your R300. Here is what happens next."));
  assert.deepEqual(steps(), [
    "Payment receivedYour receipt is on WhatsApp.",
    "2Your website goes liveToday. We message you when it is up.",
    "3Your website addressTell us if you already have one.",
    "4Your first postsReady in your portal this week.",
  ]);
  // the first step carries a tick named Done, the others are numbers
  const first = document.querySelector("ol > li");
  assert.ok(first?.querySelector('[role="img"][aria-label="Done"]'));
  assert.equal(document.querySelectorAll('ol [aria-label="Done"]').length, 1);
  assert.equal(document.querySelectorAll(".ss-spinner").length, 0);
  assert.equal(document.querySelector("[aria-busy]"), null);
  assert.ok(
    body.getByText(
      "Next time you come back, we send a code to your WhatsApp to sign you in.",
    ),
  );
});

test("the amount follows the view model", async () => {
  const { body, show } = await draw(fixture);
  show(vmWith({ amount: "R1,400" }));
  assert.ok(body.getByText("We got your R1,400. Here is what happens next."));
  assert.equal(body.queryByText(/R300/), null);
});

test("waiting: the first step is the loading state, and nothing says we got the payment or shows an amount", async () => {
  const { body } = await draw(vmWith({ state: "waiting" }));
  const first = document.querySelector("ol > li");
  assert.ok(first, "there is a first step");
  assert.equal(first.getAttribute("aria-busy"), "true");
  assert.equal(first.querySelectorAll(".ss-spinner").length, 1);
  assert.ok(first.textContent?.includes("Confirming your payment"));
  assert.equal(body.queryByText(/We got your/), null);
  assert.equal(body.queryByText(/R300/), null);
  assert.equal(body.queryByText("Payment received"), null);
  assert.equal(body.queryByRole("img", { name: "Done" }), null);
  assert.equal(body.queryByText("Thank you. You're in."), null);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Thank you. One moment.",
  );
  // the other three steps are the same as when paid
  assert.equal(steps().length, 4);
  assert.equal(
    steps()[1],
    "2Your website goes liveToday. We message you when it is up.",
  );
});

test("waiting then paid: the view model moves the screen on and the loading state goes", async () => {
  const { body, show } = await draw(vmWith({ state: "waiting" }));
  assert.ok(document.querySelector(".ss-spinner"));
  show(vmWith({ state: "paid" }));
  assert.ok(body.getByText("We got your R300. Here is what happens next."));
  assert.equal(document.querySelectorAll("[aria-busy]").length, 0);
});

test("the two ways on are links to the view model's addresses, and clicks call the host", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await draw(fixture, {
    onSetup: (event) => {
      seen.push(`setup ${event.type}`);
      event.preventDefault();
    },
    onLater: (event) => {
      seen.push(`later ${event.type}`);
      event.preventDefault();
    },
  });
  const setup = body.getByRole("link", { name: "Set up my website address" });
  const later = body.getByRole("link", { name: "Do this later" });
  assert.equal(setup.getAttribute("href"), "/domain");
  assert.equal(later.getAttribute("href"), "/home");
  fireEvent.click(setup);
  fireEvent.click(later);
  assert.deepEqual(seen, ["setup click", "later click"]);
});

test("no back arrow: the owner has just paid", async () => {
  const { body } = await draw(fixture);
  assert.equal(body.queryByRole("link", { name: "Back" }), null);
});
