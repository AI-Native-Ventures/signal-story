// entrepreneur/Training behaviour: the five steps in portal order, "2 of 5" from what is done, only the steps that are open
// are links, and "Carry on" goes to the current step. The pixels and the exact copy are checked by
// `pnpm -C portals/entrepreneur test:screens --grep Training`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import {
  type TrainingResponse,
  type TrainingVm,
  trainingVm,
} from "./Training.vm.ts";

const fixture: TrainingVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/entrepreneur/Training.json",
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

async function draw(vm: TrainingVm) {
  const { createElement } = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const { TrainingScreen } = await import("./Training.tsx");
  const opened: string[] = [];
  const onOpen = (href: string, event: { preventDefault(): void }) => {
    opened.push(href);
    event.preventDefault();
  };
  const view = render(createElement(TrainingScreen, { vm, onOpen }));
  const show = (next: TrainingVm) =>
    view.rerender(createElement(TrainingScreen, { vm: next, onOpen }));
  return { ...view, show, opened, fireEvent, body: within(document.body) };
}

/** The server's answer, in the admin board's order (not the portal's), with the first `done` steps finished. */
function response(done: string[]): TrainingResponse {
  const step = (
    slug: string,
    title: string,
    extra: Partial<TrainingResponse["steps"][number]> = {},
  ) => ({
    slug,
    title,
    done: done.includes(slug),
    ...extra,
  });
  return {
    name: "Nandi P.",
    steps: [
      step("practice", "Practice call"),
      step("call", "How a call goes", { minutes: 4 }),
      step("quiz", "Quiz", { questions: 8 }),
      step("sell", "What we sell and what it costs", { minutes: 3 }),
      step("earn", "How you earn", { minutes: 2 }),
    ],
  };
}

// ---- the view model -------------------------------------------------------------------------------------------------

test("steps come in the portal order whatever order the server sends them", () => {
  const vm = trainingVm(response([]));
  assert.deepEqual(
    vm.steps.map((s) => s.title),
    [
      "What we sell and what it costs",
      "How you earn",
      "How a call goes",
      "Quiz",
      "Practice call",
    ],
  );
  assert.deepEqual(
    vm.steps.map((s) => s.detail),
    [
      "3 minutes",
      "2 minutes",
      "4 minutes",
      "8 questions",
      "An agent plays the owner",
    ],
  );
});

test("two lessons done is '2 of 5', the next one is current and the rest wait", () => {
  const vm = trainingVm(response(["sell", "earn"]));
  assert.equal(vm.done, 2);
  assert.equal(vm.total, 5);
  assert.deepEqual(
    vm.steps.map((s) => s.state),
    ["done", "done", "current", "todo", "todo"],
  );
  assert.deepEqual(
    vm.steps.map((s) => s.href),
    ["/training/sell", "/training/earn", "/training/call", null, null],
  );
  assert.equal(vm.carryOnHref, "/training/call");
});

test("the first step that is not done is the current one, even when a later one was done", () => {
  const vm = trainingVm(response(["earn"]));
  assert.deepEqual(
    vm.steps.map((s) => s.state),
    ["current", "done", "todo", "todo", "todo"],
  );
  assert.equal(vm.carryOnHref, "/training/sell");
});

test("one minute and one question are singular; a step the portal does not know is left out", () => {
  const vm = trainingVm({
    name: "Nandi P.",
    steps: [
      { slug: "sell", title: "What we sell", minutes: 1, done: false },
      { slug: "quiz", title: "Quiz", questions: 1, done: false },
      { slug: "surprise", title: "Not drawn", done: false },
    ],
  });
  assert.deepEqual(
    vm.steps.map((s) => s.detail),
    ["1 minute", "1 question"],
  );
  assert.equal(vm.total, 2);
});

test("with every step done Carry on opens the calls", () => {
  const vm = trainingVm(response(["sell", "earn", "call", "quiz", "practice"]));
  assert.equal(vm.done, 5);
  assert.equal(vm.carryOnHref, "/calls");
});

// ---- the screen -----------------------------------------------------------------------------------------------------

test("the five steps are drawn in order with '2 of 5' in the header", async () => {
  const { body } = await draw(fixture);
  assert.equal(body.getByRole("heading", { level: 1 }).textContent, "Training");
  const items = body.getAllByRole("listitem").map((li) => li.textContent);
  assert.equal(items.length, 5);
  assert.ok(items[0]?.includes("What we sell and what it costs"));
  assert.ok(items[1]?.includes("How you earn"));
  assert.ok(items[2]?.includes("How a call goes"));
  assert.ok(items[3]?.includes("Quiz"));
  assert.ok(items[4]?.includes("Practice call"));
  assert.ok(body.getAllByText("2 of 5").length >= 1);
  const bar = body.getByRole("progressbar");
  assert.equal(bar.getAttribute("aria-valuenow"), "2");
  assert.equal(bar.getAttribute("aria-valuemax"), "5");
});

test("only the done steps and the current one are links; the steps to come are not", async () => {
  const { body } = await draw(fixture);
  const hrefs = body.getAllByRole("link").map((a) => a.getAttribute("href"));
  assert.deepEqual(hrefs, [
    "/training/sell",
    "/training/earn",
    "/training/call",
    "/training/call",
  ]);
  assert.equal(body.queryByRole("link", { name: /Quiz/ }), null);
  assert.equal(body.queryByRole("link", { name: /Practice call/ }), null);
  const current = body.getByRole("link", { name: /How a call goes/ });
  assert.equal(current.getAttribute("aria-current"), "step");
});

test("a step and Carry on report the click with their address", async () => {
  const { body, opened, fireEvent } = await draw(fixture);
  fireEvent.click(body.getByRole("link", { name: /How you earn/ }));
  fireEvent.click(body.getByRole("link", { name: "Carry on" }));
  assert.deepEqual(opened, ["/training/earn", "/training/call"]);
});

test("a modified click on a step row is left to the browser and does not report the click", async () => {
  const { body, opened, fireEvent } = await draw(fixture);
  fireEvent.click(body.getByRole("link", { name: /How you earn/ }), {
    metaKey: true,
  });
  assert.deepEqual(opened, []);
  fireEvent.click(body.getByRole("link", { name: /How you earn/ }));
  assert.deepEqual(opened, ["/training/earn"]);
});

test("a new view model moves the progress and the links (nothing is kept from the first)", async () => {
  const { body, show } = await draw(fixture);
  show(trainingVm(response(["sell", "earn", "call"])));
  assert.equal(
    body.getByRole("progressbar").getAttribute("aria-valuenow"),
    "3",
  );
  assert.equal(
    body.getByRole("link", { name: "Carry on" }).getAttribute("href"),
    "/training/quiz",
  );
  assert.ok(body.getByRole("link", { name: /Quiz/ }));
  assert.ok(body.getAllByText("3 of 5").length >= 1);
});
