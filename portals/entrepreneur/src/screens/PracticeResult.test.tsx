// entrepreneur/Practice (the result) behaviour: the four checks tick from the view model, only an unticked one shows the
// "Try:" line, a browser that cannot listen cannot start the call again, and the builder turns the server answer into the
// model. Pixels and exact copy: `pnpm -C portals/entrepreneur test:screens --grep Practice`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import {
  type PracticeResultVm,
  callDuration,
  practiceResultVm,
} from "./PracticeResult.vm.ts";

const fixture: PracticeResultVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/entrepreneur/Practice.json",
    ),
    "utf8",
  ),
);
const allTicked = (): PracticeResultVm => ({
  ...fixture,
  checks: fixture.checks.map((c) => ({ ...c, ticked: true })),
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

async function draw(vm: PracticeResultVm) {
  const { createElement } = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const { PracticeResultScreen } = await import("./PracticeResult.tsx");
  const opened: string[] = [];
  let listened = 0;
  render(
    createElement(PracticeResultScreen, {
      vm,
      onListen: () => {
        listened += 1;
      },
      onOpen: (href: string, event: { preventDefault(): void }) => {
        opened.push(href);
        event.preventDefault();
      },
    }),
  );
  return {
    opened,
    listened: () => listened,
    fireEvent,
    body: within(document.body),
  };
}

test("Passed, the title and the summary line come from the view model", async () => {
  const { body } = await draw(fixture);
  assert.ok(body.getByText("Passed"));
  assert.ok(body.getByRole("heading", { name: "Your practice call" }));
  assert.ok(body.getByText("2 minutes 40 with a salon owner."));
});

test("the four checks show, and only the unticked one has a Try line", async () => {
  const { body } = await draw(fixture);
  const labels = body
    .getAllByRole("listitem")
    .map((li) => li.textContent ?? "");
  assert.equal(labels.length, 4);
  assert.ok(labels[0]?.startsWith("Said who you are"));
  assert.ok(labels[3]?.includes("Asked for the next step"));
  assert.ok(labels[3]?.includes("Try: “Shall I send you the link to start?”"));
  assert.equal(
    body.queryAllByText(/^Try:/).length,
    1,
    "ticked checks show no Try line",
  );
});

test("every check ticked shows no Try line at all, and a different unticked check shows its own", async () => {
  const done = await draw(allTicked());
  assert.equal(done.body.queryAllByText(/^Try:/).length, 0);
  const { cleanup } = await import("@testing-library/react");
  cleanup();
  const other = await draw({
    ...allTicked(),
    checks: allTicked().checks.map((c) =>
      c.id === "said_who" ? { ...c, ticked: false } : c,
    ),
  });
  assert.equal(other.body.queryAllByText(/^Try:/).length, 1);
  assert.ok(other.body.getByText(/^Try: “Hi, it is Nandi/));
});

test("Listen to the call reports the press", async () => {
  const { body, fireEvent, listened } = await draw(fixture);
  fireEvent.click(body.getByRole("button", { name: "Listen to the call" }));
  assert.equal(listened(), 1);
});

test("Start my 5 trial calls goes to the calls list, and the practice call can be done again", async () => {
  const { body, fireEvent, opened } = await draw(fixture);
  fireEvent.click(body.getByRole("link", { name: "Start my 5 trial calls" }));
  fireEvent.click(
    body.getByRole("link", { name: "Do the practice call again" }),
  );
  assert.deepEqual(opened, ["/calls", "/training/practice"]);
});

test("a browser that cannot listen: the call cannot be started again, and the screen says why", async () => {
  const { body, fireEvent, opened } = await draw({
    ...fixture,
    supported: false,
  });
  assert.ok(body.getByText("Use Chrome or Safari"));
  const again = body
    .getByText("Do the practice call again")
    .closest("a,button");
  assert.equal(again?.getAttribute("aria-disabled"), "true");
  if (again) fireEvent.click(again);
  assert.deepEqual(opened, []);
});

test("when listening works there is no warning", async () => {
  const { body } = await draw(fixture);
  assert.equal(body.queryByText("Use Chrome or Safari"), null);
});

test("not passed: no trial calls button, the call again is the main button", async () => {
  const { body } = await draw({ ...fixture, passed: false });
  assert.equal(body.queryByText("Start my 5 trial calls"), null);
  assert.ok(body.getByText("Do the practice call again"));
});

test("callDuration says minutes and seconds the way the line reads", () => {
  assert.equal(callDuration(160), "2 minutes 40");
  assert.equal(callDuration(60), "1 minute");
  assert.equal(callDuration(120), "2 minutes");
  assert.equal(callDuration(45), "45 seconds");
});

test("practiceResultVm ticks a check only when the server says true", () => {
  const vm = practiceResultVm("Nandi P.", {
    passed: true,
    seconds: 160,
    owner: "salon owner",
    checks: { said_who: true, said_why: true, sent_link: false },
  });
  assert.deepEqual(
    vm.checks.map((c) => [c.id, c.ticked]),
    [
      ["said_who", true],
      ["said_why", true],
      ["sent_link", false],
      ["asked_next_step", false],
    ],
  );
  assert.equal(vm.duration, "2 minutes 40");
});
