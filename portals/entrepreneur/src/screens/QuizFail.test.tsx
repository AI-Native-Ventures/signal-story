// entrepreneur/QuizFail behaviour: the score, how many more she needs and the review list come from the view model, and the
// two ways on are links the app can take over. Pixels and exact copy: `pnpm -C portals/entrepreneur test:screens --grep QuizFail`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import { type QuizFailVm, quizFailVm } from "./QuizFail.vm.ts";

const fixture: QuizFailVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/entrepreneur/QuizFail.json",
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

async function draw(vm: QuizFailVm) {
  const { createElement } = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const { QuizFailScreen } = await import("./QuizFail.tsx");
  const opened: string[] = [];
  const onOpen = (href: string, event: { preventDefault(): void }) => {
    opened.push(href);
    event.preventDefault();
  };
  render(createElement(QuizFailScreen, { vm, onOpen }));
  return { opened, fireEvent, body: within(document.body) };
}

test("5 of 8, one more to pass, you need 6, and the three things to look at", async () => {
  const { body } = await draw(fixture);
  assert.ok(body.getByText("5 of 8"));
  assert.ok(body.getByRole("heading", { name: "One more to pass" }));
  assert.ok(body.getByText("You need 6. Here is what to look at."));
  for (const item of fixture.review) {
    assert.ok(body.getByText(item.question));
    assert.ok(body.getByText(item.answer));
  }
  assert.equal(fixture.review.length, 3);
});

test("two short says how many more, from needed minus score", async () => {
  const { body } = await draw({ ...fixture, score: 4 });
  assert.ok(body.getByRole("heading", { name: "2 more to pass" }));
});

test("Try again goes to question 1 of the quiz and Read the lessons again goes to the training list", async () => {
  const { body, fireEvent, opened } = await draw(fixture);
  const again = body.getByRole("link", { name: "Try again" });
  assert.equal(again.getAttribute("href"), "/training/quiz");
  fireEvent.click(again);
  const lessons = body.getByRole("link", { name: "Read the lessons again" });
  assert.equal(lessons.getAttribute("href"), "/training");
  fireEvent.click(lessons);
  assert.deepEqual(opened, ["/training/quiz", "/training"]);
});

test("quizFailVm builds the screen's model from the server answer", () => {
  const vm = quizFailVm("Nandi P.", {
    score: 5,
    total: 8,
    needed: 6,
    wrong: [{ question: "Q?", answer: "A." }],
  });
  assert.deepEqual(vm.review, [{ question: "Q?", answer: "A." }]);
  assert.equal(vm.tryAgainHref, "/training/quiz");
  assert.equal(vm.needed - vm.score, 1);
});
