// entrepreneur/Lesson, Lesson1, Lesson2 behaviour: one screen draws every block kind, the header counts the step, "Next" on
// the last lesson opens the quiz, and a person with an agreement to sign sees the Agreement first. The pixels and the exact
// copy are checked by `pnpm -C portals/entrepreneur test:screens --grep Lesson`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import type { AgreementVm } from "./Agreement.vm.ts";
import {
  BLOCK_KINDS,
  type LessonVm,
  lessonBlock,
  lessonVm,
} from "./Lesson.vm.ts";

const fixtures = path.resolve(
  import.meta.dirname,
  "../../../../ui-refs/fixtures/entrepreneur",
);
const load = (name: string): LessonVm =>
  JSON.parse(readFileSync(path.join(fixtures, `${name}.json`), "utf8"));
const agreement: AgreementVm = JSON.parse(
  readFileSync(path.join(fixtures, "Agreement.json"), "utf8"),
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

async function draw(vm: LessonVm, extra: Record<string, unknown> = {}) {
  const { createElement } = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const { LessonScreen } = await import("./Lesson.tsx");
  const opened: string[] = [];
  const onOpen = (href: string, event: { preventDefault(): void }) => {
    opened.push(href);
    event.preventDefault();
  };
  const view = render(createElement(LessonScreen, { vm, onOpen, ...extra }));
  const show = (next: LessonVm) =>
    view.rerender(createElement(LessonScreen, { vm: next, onOpen, ...extra }));
  return { ...view, show, opened, fireEvent, body: within(document.body) };
}

// ---- the view model -------------------------------------------------------------------------------------------------

test("the header counts the step in portal order: What we sell 1 of 5, How you earn 2 of 5, How a call goes 3 of 5", () => {
  const blocks: unknown[] = [];
  assert.equal(lessonVm({ slug: "sell", title: "A", blocks }).position, 1);
  assert.equal(lessonVm({ slug: "earn", title: "B", blocks }).position, 2);
  const call = lessonVm({ slug: "call", title: "C", blocks });
  assert.equal(call.position, 3);
  assert.equal(call.total, 5);
});

test("Next goes to the next lesson, and on the last lesson to the quiz", () => {
  const blocks: unknown[] = [];
  assert.equal(
    lessonVm({ slug: "sell", title: "A", blocks }).nextHref,
    "/training/earn",
  );
  assert.equal(
    lessonVm({ slug: "earn", title: "B", blocks }).nextHref,
    "/training/call",
  );
  assert.equal(
    lessonVm({ slug: "call", title: "C", blocks }).nextHref,
    "/training/quiz",
  );
});

test("a block of a kind the screen does not know, or with the wrong shape, is dropped (never guessed at)", () => {
  const vm = lessonVm({
    slug: "sell",
    title: "A",
    blocks: [
      { kind: "video", url: "https://example.test/x" },
      { kind: "callout" },
      { kind: "callout", text: "Kept." },
      "not a block",
      null,
      { kind: "check_list", items: ["One", 2, "Three"] },
    ],
  });
  assert.deepEqual(vm.blocks, [
    { kind: "callout", text: "Kept." },
    { kind: "check_list", items: ["One", "Three"] },
  ]);
  assert.equal(lessonBlock({ kind: "price_card", price: "R1" }), null);
});

test("needsSignature without an agreement fails closed instead of downgrading to the lesson", () => {
  const response = { slug: "sell", title: "A", blocks: [] };
  const withIt = lessonVm(response, { needsSignature: true, agreement });
  assert.equal(withIt.needsSignature, true);
  assert.equal(
    withIt.needsSignature && "agreement" in withIt ? withIt.agreement : null,
    agreement,
  );
  const withoutIt = lessonVm(response, { needsSignature: true });
  assert.equal(withoutIt.needsSignature, true);
  assert.equal(
    withoutIt.needsSignature && "agreement" in withoutIt
      ? withoutIt.agreement
      : "no agreement field",
    null,
  );
  assert.equal(
    lessonVm(response, { needsSignature: false, agreement }).needsSignature,
    false,
  );
});

// ---- the screen -----------------------------------------------------------------------------------------------------

test("every block kind renders", async () => {
  assert.deepEqual([...BLOCK_KINDS].sort(), [
    "callout",
    "check_list",
    "earn_table",
    "number_list",
    "price_card",
    "quote",
    "text",
  ]);
  const vm = lessonVm({
    slug: "sell",
    title: "All of them",
    blocks: [
      { kind: "price_card", price: "R500 a month", text: "The small plan." },
      {
        kind: "number_list",
        items: [
          { title: "First step", text: "Do it." },
          { title: "Second step", quote: "Say it." },
        ],
      },
      { kind: "check_list", items: ["Tick one", "Tick two"] },
      { kind: "quote", text: "A line to say." },
      { kind: "callout", text: "A **bold** word." },
      {
        kind: "earn_table",
        rows: [
          { label: "She earns", value: "R150 a month", strong: true },
          { label: "Paid", value: "Monthly" },
        ],
      },
      { kind: "text", text: "Just a paragraph." },
    ],
  });
  const { body } = await draw(vm);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "All of them",
  );
  assert.ok(body.getByText("R500 a month"));
  assert.ok(body.getByText("The small plan."));
  const numbered = body.getAllByRole("listitem").map((li) => li.textContent);
  assert.ok(
    numbered.some(
      (text) => text?.includes("First step") && text.includes("Do it."),
    ),
  );
  assert.ok(
    numbered.some(
      (text) => text?.includes("Second step") && text.includes("“Say it.”"),
    ),
    "a quote is shown in quotes",
  );
  assert.ok(numbered.includes("Tick one") && numbered.includes("Tick two"));
  assert.ok(body.getByText("“A line to say.”"));
  const bold = body.getByText("bold");
  assert.equal(bold.tagName, "B");
  assert.equal(bold.parentElement?.textContent, "A bold word.");
  assert.ok(
    body.getByText("She earns") &&
      body.getByText("R150 a month") &&
      body.getByText("Monthly"),
  );
  assert.ok(body.getByText("Just a paragraph."));
});

test("a lesson's words are text, never markup", async () => {
  const vm = lessonVm({
    slug: "sell",
    title: "<i>Title</i>",
    blocks: [
      { kind: "callout", text: "<img src=x onerror=alert(1)> and **bold**" },
    ],
  });
  const { container } = await draw(vm);
  assert.equal(container.querySelector("img"), null);
  assert.equal(container.querySelector("h1 i"), null);
  assert.ok(
    container.textContent?.includes("<img src=x onerror=alert(1)> and bold"),
  );
});

test("the header says '3 of 5' for How a call goes and '1 of 5' for What we sell", async () => {
  const call = await draw(load("Lesson"));
  assert.ok(call.body.getByText("3 of 5"));
  call.unmount();
  const sell = await draw(load("Lesson1"));
  assert.ok(sell.body.getByText("1 of 5"));
});

test("Next on the last lesson opens /training/quiz, and reports the click with that address", async () => {
  const { body, opened, fireEvent } = await draw(load("Lesson"));
  const next = body.getByRole("link", { name: "Next" });
  assert.equal(next.getAttribute("href"), "/training/quiz");
  fireEvent.click(next);
  assert.deepEqual(opened, ["/training/quiz"]);
});

test("the back arrow goes to the training list and reports the click", async () => {
  const { body, opened, fireEvent } = await draw(load("Lesson2"));
  const back = body.getByRole("link", { name: "Back" });
  assert.equal(back.getAttribute("href"), "/training");
  fireEvent.click(back);
  assert.deepEqual(opened, ["/training"]);
});

test("a new lesson replaces the old one (nothing is kept from the first)", async () => {
  const { body, show } = await draw(load("Lesson1"));
  assert.ok(body.getByText("R500 a month"));
  show(load("Lesson2"));
  assert.equal(body.queryByText("R500 a month"), null);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "How you earn",
  );
  assert.equal(
    body.getByRole("link", { name: "Next" }).getAttribute("href"),
    "/training/call",
  );
});

test("needsSignature: true shows the Agreement first, not the lesson, and its handlers work", async () => {
  const lesson = load("Lesson1");
  const vm: LessonVm = {
    ...lesson,
    needsSignature: true,
    agreement: { ...agreement, agreed: false },
  };
  let signed = 0;
  const { body, fireEvent } = await draw(vm, {
    agreement: { onSign: () => (signed += 1) },
  });
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Your agreement",
  );
  assert.equal(body.queryByText("What we sell and what it costs"), null);
  assert.equal(body.queryByRole("link", { name: "Next" }), null);
  fireEvent.click(
    body.getByRole("button", { name: "Sign with a WhatsApp code" }),
  );
  assert.equal(signed, 0, "not ticked yet");
  fireEvent.click(body.getByRole("checkbox"));
  fireEvent.click(
    body.getByRole("button", { name: "Sign with a WhatsApp code" }),
  );
  assert.equal(signed, 1);
});

test("needsSignature: true without an agreement shows an explicit error, not the lesson", async () => {
  const vm = lessonVm(
    { slug: "sell", title: "A lesson that must not show", blocks: [] },
    { needsSignature: true },
  );
  const { body } = await draw(vm);
  assert.ok(body.getByText("You need to sign the agreement first."));
  assert.equal(body.queryByText("A lesson that must not show"), null);
  assert.equal(body.queryByRole("link", { name: "Next" }), null);
  assert.equal(body.queryByRole("heading", { name: "Your agreement" }), null);
});

test("needsSignature: false shows the lesson", async () => {
  const { body } = await draw(load("Lesson"));
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "How a call goes",
  );
  assert.equal(body.queryByRole("heading", { name: "Your agreement" }), null);
});
