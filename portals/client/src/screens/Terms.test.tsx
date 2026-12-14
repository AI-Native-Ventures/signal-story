// client/Terms behaviour: the numbers come from the view model, the lawyer's text is shown as given, and both ways back
// (the arrow and "Back to payment") are links to vm.backHref that call onBack. The pixels and the exact copy are checked
// by `pnpm -C portals/client test:screens` (visual entry client/Terms); this file checks what a picture cannot.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import type { TermsVm } from "./Terms.vm.ts";

const fixture: TermsVm = JSON.parse(
  readFileSync(path.resolve(import.meta.dirname, "../../../../ui-refs/fixtures/client/Terms.json"), "utf8"),
);
const vmWith = (patch: Partial<TermsVm>): TermsVm => ({ ...fixture, ...patch });

const dom = new JSDOM("<!doctype html><html><body></body></html>", { url: "http://localhost" });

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

async function draw(vm: TermsVm, onBack?: (event: { type: string; preventDefault(): void }) => void) {
  const { createElement } = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const { TermsScreen } = await import("./Terms.tsx");
  const view = render(createElement(TermsScreen, { vm, onBack }));
  // `show` hands the same screen a new view model, as the app does when the plan settings change.
  const show = (next: TermsVm) => view.rerender(createElement(TermsScreen, { vm: next, onBack }));
  return { ...view, show, fireEvent, body: within(document.body) };
}

test("one h1, the nine plain lines as a list, the numbers from the view model", async () => {
  const { body } = await draw(fixture);
  assert.equal(body.getAllByRole("heading", { level: 1 }).length, 1);
  assert.equal(body.getByRole("heading", { level: 1 }).textContent, "The terms, in plain words");
  const items = body.getAllByRole("listitem").map((li) => li.textContent);
  assert.deepEqual(items, [
    "You pay R500 a month, on the 25th. There is no setup fee.",
    "We message you in the app. WhatsApp only tells you there is something new.",
    "Your first payment only covers the days left until the 25th.",
    "Your website goes live after your first payment.",
    "You can cancel any time. There is no contract period.",
    "If you cancel, your website comes down. Or you can buy it for R5,000.",
    "Your website address always belongs to you.",
    "You get 3 posts a week, ready for you to post.",
    "We only use your details to run your website and posts.",
  ]);
  assert.ok(body.getByText("The full legal version is below."));
});

test("a new view model changes the numbers on screen (nothing is seeded once)", async () => {
  const { body, show } = await draw(fixture);
  show(vmWith({ monthlyPrice: "R650", payDay: "1st", buyOutPrice: "R6,500" }));
  const items = body.getAllByRole("listitem").map((li) => li.textContent);
  assert.equal(items[0], "You pay R650 a month, on the 1st. There is no setup fee.");
  assert.equal(items[2], "Your first payment only covers the days left until the 1st.");
  assert.equal(items[5], "If you cancel, your website comes down. Or you can buy it for R6,500.");
});

test("the business name and the lawyer's text come from the view model, as given", async () => {
  const { body, show } = await draw(fixture);
  assert.ok(body.getByText("Kasi Coals"));
  assert.ok(body.getByText("[FULL TERMS AND PRIVACY NOTICE, WRITTEN BY A LAWYER]"));
  show(vmWith({ businessName: "Mama Zodwa Hair", legalText: "Clause 1. <b>Not markup</b> & more." }));
  assert.ok(body.getByText("Mama Zodwa Hair"));
  assert.equal(body.queryByText("Kasi Coals"), null);
  const legal = body.getByText("Clause 1. <b>Not markup</b> & more.");
  assert.equal(legal.querySelector("b"), null, "the legal text is text, never markup");
});

test("the back arrow and Back to payment are links to vm.backHref, and follow a new one", async () => {
  const { body, show } = await draw(fixture);
  const arrow = body.getByRole("link", { name: "Back" });
  const button = body.getByRole("link", { name: "Back to payment" });
  assert.equal(arrow.getAttribute("href"), "/pay");
  assert.equal(button.getAttribute("href"), "/pay");
  show(vmWith({ backHref: "/pay/plans" }));
  assert.equal(body.getByRole("link", { name: "Back" }).getAttribute("href"), "/pay/plans");
  assert.equal(body.getByRole("link", { name: "Back to payment" }).getAttribute("href"), "/pay/plans");
});

test("a click on either way back calls onBack once with the click", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await draw(fixture, (event) => {
    seen.push(event.type);
    event.preventDefault();
  });
  fireEvent.click(body.getByRole("link", { name: "Back" }));
  assert.deepEqual(seen, ["click"]);
  fireEvent.click(body.getByRole("link", { name: "Back to payment" }));
  assert.deepEqual(seen, ["click", "click"]);
});

test("the legal text sits in the grey panel under the list, after the nine lines", async () => {
  const { body } = await draw(fixture);
  const list = body.getByRole("list");
  const legal = body.getByText("[FULL TERMS AND PRIVACY NOTICE, WRITTEN BY A LAWYER]");
  assert.ok(list.compareDocumentPosition(legal) & dom.window.Node.DOCUMENT_POSITION_FOLLOWING);
});
