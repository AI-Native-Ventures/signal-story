// entrepreneur/Quiz behaviour: "3 of 8" from the position, Check waits for a pick, the questions walk forward and back, and
// the last Check hands all eight answers over once. The pixels and the exact copy are checked by
// `pnpm -C portals/entrepreneur test:screens --grep Quiz`; this file checks what a picture cannot.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import type { QuizAnswer, QuizVm } from "./Quiz.vm.ts";

const fixture: QuizVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/entrepreneur/Quiz.json",
    ),
    "utf8",
  ),
);
const fresh = (patch: Partial<QuizVm> = {}): QuizVm => ({
  ...fixture,
  index: 0,
  picked: {},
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

async function draw(vm: QuizVm) {
  const { createElement } = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const { QuizScreen } = await import("./Quiz.tsx");
  const sent: QuizAnswer[][] = [];
  let backs = 0;
  const props = {
    onSubmit: (answers: QuizAnswer[]) => sent.push(answers),
    onBack: () => {
      backs += 1;
    },
  };
  const view = render(createElement(QuizScreen, { vm, ...props }));
  const show = (next: QuizVm) =>
    view.rerender(createElement(QuizScreen, { vm: next, ...props }));
  const body = within(document.body);
  const check = () => body.getByRole("button", { name: "Check" });
  const pick = (text: string) => fireEvent.click(body.getByText(text));
  return {
    ...view,
    show,
    sent,
    backs: () => backs,
    fireEvent,
    body,
    check,
    pick,
  };
}

test("the position reads 3 of 8, and the question and its answers come from the view model", async () => {
  const { body } = await draw(fixture);
  assert.ok(body.getByText("3 of 8"));
  assert.ok(body.getByText("Question 3"));
  assert.ok(
    body.getByRole("heading", {
      name: "The owner says R500 is too much. What do you say?",
    }),
  );
  assert.equal(
    body.getAllByRole("button", { pressed: false }).length,
    2,
    "the two other answers",
  );
  assert.equal(
    body
      .getByText("“It is the website and 12 posts a month. Cancel any time.”")
      .closest("button")
      ?.getAttribute("aria-pressed"),
    "true",
  );
});

test("Check is disabled until an answer is chosen, and a click on it does nothing", async () => {
  const { check, pick, fireEvent, sent } = await draw(fresh());
  assert.equal(check().getAttribute("aria-disabled"), "true");
  fireEvent.click(check());
  assert.equal(
    document.body.textContent?.includes("1 of 8"),
    true,
    "still on question 1",
  );
  pick("After 30 days.");
  assert.equal(check().getAttribute("aria-disabled"), null);
  assert.equal(sent.length, 0);
});

test("Check moves to the next question, which starts with nothing picked", async () => {
  const { body, check, pick, fireEvent } = await draw(fresh());
  pick("After 30 days.");
  fireEvent.click(check());
  assert.ok(body.getByText("2 of 8"));
  assert.ok(body.getByText("Question 2"));
  assert.ok(
    body.getByRole("heading", { name: "Can you take cash from an owner?" }),
  );
  assert.equal(check().getAttribute("aria-disabled"), "true");
});

test("Back on question 2 steps to question 1 and keeps the pick; on question 1 it leaves the quiz", async () => {
  const { body, check, pick, fireEvent, backs } = await draw(fresh());
  pick("After 30 days.");
  fireEvent.click(check());
  fireEvent.click(body.getByRole("link", { name: "Back" }));
  assert.ok(body.getByText("1 of 8"));
  assert.equal(backs(), 0, "stepping back a question is not leaving");
  assert.equal(
    body
      .getByText("After 30 days.")
      .closest("button")
      ?.getAttribute("aria-pressed"),
    "true",
  );
  fireEvent.click(body.getByRole("link", { name: "Back" }));
  assert.equal(backs(), 1);
});

test("the last Check posts all eight answers, in question order, once", async () => {
  const { body, check, fireEvent, sent } = await draw(
    fresh({
      index: 7,
      picked: Object.fromEntries(
        fixture.questions.slice(0, 7).map((q) => [q.id, "a"]),
      ),
    }),
  );
  assert.ok(body.getByText("8 of 8"));
  fireEvent.click(body.getByText("A price list."));
  fireEvent.click(check());
  fireEvent.click(check());
  fireEvent.click(check());
  assert.equal(sent.length, 1, "double taps must post once");
  assert.equal(sent[0]?.length, 8);
  assert.deepEqual(
    sent[0]?.map((a) => a.questionId),
    fixture.questions.map((q) => q.id),
  );
  assert.deepEqual(sent[0]?.[7], { questionId: "q8", optionId: "c" });
});

test("the last Check posts nothing while an earlier question has no pick", async () => {
  const { check, fireEvent, sent, body } = await draw(
    fresh({ index: 7, picked: {} }),
  );
  fireEvent.click(body.getByText("A price list."));
  fireEvent.click(check());
  assert.equal(sent.length, 0);
});

test("a submitting view model shows the busy button and ignores taps", async () => {
  const { check, fireEvent, sent } = await draw(
    fresh({
      index: 7,
      picked: Object.fromEntries(fixture.questions.map((q) => [q.id, "a"])),
      submitting: true,
    }),
  );
  fireEvent.click(check());
  assert.equal(sent.length, 0);
});

test("a new view model (Try again) starts over at question 1 with nothing picked", async () => {
  const { body, show } = await draw(fixture);
  assert.ok(body.getByText("3 of 8"));
  show(fresh());
  assert.ok(body.getByText("1 of 8"));
  assert.equal(body.getByText("When is the first payment?").tagName, "H1");
});
