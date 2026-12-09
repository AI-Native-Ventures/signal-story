// P6-T09: the Browser "now" screen. The look is checked by the board pixel check (pnpm -C desktop test:screens --grep Browser);
// this is what the lists and buttons promise and what a person does with them.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});
const fixture = JSON.parse(
  readFileSync(
    fileURLToPath(
      new URL(
        "../../../../../ui-refs/fixtures/admin/Browser.json",
        import.meta.url,
      ),
    ),
    "utf8",
  ),
);
const fromFixture = () => structuredClone(fixture);

before(() => {
  Object.assign(globalThis, {
    document: dom.window.document,
    HTMLElement: dom.window.HTMLElement,
    IS_REACT_ACT_ENVIRONMENT: true,
    window: dom.window,
  });
});
afterEach(async () => {
  const { cleanup } = await import("@testing-library/react");
  cleanup();
});
after(() => dom.window.close());

async function show(props) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { NowScreen } = await import("./NowScreen.tsx");
  const view = rtl.render(createElement(NowScreen, props));
  const rerender = (next) => view.rerender(createElement(NowScreen, next));
  return { ...rtl, container: view.container, rerender };
}

test("now lists as drawn", () => {
  const vm = fromFixture();
  assert.deepEqual([vm.waiting.length, vm.working.length], [1, 2]);
  assert.deepEqual(
    vm.driven.ask.checks.map((c) => c.key),
    ["page", "words_and_picture", "not_there_already"],
  );
  assert.equal(vm.driven.steps.length, 4);
});

test("the lists, the tab the agent is in and its ask are on screen", async () => {
  const t = await show({ vm: fromFixture() });
  const waiting = t.screen.getByRole("list", { name: "Waiting for you" });
  const working = t.screen.getByRole("list", { name: "Working" });
  assert.equal(waiting.querySelectorAll("a").length, 1);
  assert.equal(working.querySelectorAll("a").length, 2);
  assert.ok(t.screen.getByRole("group", { name: "Agent browser" }));
  assert.ok(
    t.screen.getByText("Publisher is driving. It has stopped at a button."),
  );
  assert.ok(
    t.screen.getByRole("heading", {
      name: "Schedule 3 posts for Royal Funeral Services?",
    }),
  );
  const steps = t.screen.getByRole("heading", { name: "Steps" });
  assert.ok(steps);
});

test("each item is a link; the one the frame shows is the current one", async () => {
  const t = await show({ vm: fromFixture() });
  const meta = t.screen.getByRole("link", { name: /Meta Business Suite/ });
  assert.equal(meta.getAttribute("href"), "#browser/now/meta-publisher");
  assert.equal(meta.getAttribute("aria-current"), "true");
  const scout = t.screen.getByRole("link", {
    name: /facebook.com\/sunriseupholstery/,
  });
  assert.equal(scout.getAttribute("href"), "#browser/now/facebook-scout");
  assert.equal(scout.getAttribute("aria-current"), null);
});

test("a plain click on an item reports its id, a Cmd or Ctrl click is left to the browser", async () => {
  const opened = [];
  const t = await show({
    vm: fromFixture(),
    onOpen: (id) => opened.push(id),
  });
  const scout = t.screen.getByRole("link", {
    name: /facebook.com\/sunriseupholstery/,
  });
  t.fireEvent.click(scout);
  assert.deepEqual(opened, ["facebook-scout"]);
  t.fireEvent.click(scout, { metaKey: true });
  t.fireEvent.click(scout, { ctrlKey: true });
  assert.deepEqual(opened, ["facebook-scout"]);
});

test("Approve, Edit, Skip, Take over and Pause each report the item the frame shows, once", async () => {
  const calls = [];
  const rec = (name) => (id) => calls.push([name, id]);
  const t = await show({
    vm: fromFixture(),
    onApprove: rec("approve"),
    onEdit: rec("edit"),
    onSkip: rec("skip"),
    onTakeOver: rec("takeOver"),
    onPause: rec("pause"),
  });
  for (const name of ["Approve", "Edit", "Skip", "Take over", "Pause"]) {
    t.fireEvent.click(t.screen.getByRole("button", { name }));
  }
  assert.deepEqual(calls, [
    ["approve", "meta-publisher"],
    ["edit", "meta-publisher"],
    ["skip", "meta-publisher"],
    ["takeOver", "meta-publisher"],
    ["pause", "meta-publisher"],
  ]);
});

test("Stop asking for this client reports the value it asks for, moves at once and follows the view model after", async () => {
  const calls = [];
  const vm = fromFixture();
  const t = await show({ vm, onStopAsking: (id, on) => calls.push([id, on]) });
  const sw = () =>
    t.screen.getByRole("switch", { name: "Stop asking for this client" });
  assert.equal(sw().getAttribute("aria-checked"), "false");
  t.fireEvent.click(sw());
  assert.deepEqual(calls, [["meta-publisher", true]]);
  assert.equal(sw().getAttribute("aria-checked"), "true");
  // The view model then says what is saved, and the switch follows it.
  const next = fromFixture();
  next.driven.ask.stopAsking = true;
  t.rerender({ vm: next, onStopAsking: () => {} });
  assert.equal(sw().getAttribute("aria-checked"), "true");
  const back = fromFixture();
  t.rerender({ vm: back, onStopAsking: () => {} });
  assert.equal(sw().getAttribute("aria-checked"), "false");
});

test("a press on one item's switch is not shown on the next item", async () => {
  const t = await show({ vm: fromFixture(), onStopAsking: () => {} });
  const sw = () =>
    t.screen.getByRole("switch", { name: "Stop asking for this client" });
  t.fireEvent.click(sw());
  assert.equal(sw().getAttribute("aria-checked"), "true");
  const other = fromFixture();
  other.driven.itemId = "facebook-scout";
  t.rerender({ vm: other, onStopAsking: () => {} });
  assert.equal(sw().getAttribute("aria-checked"), "false");
});

test("every check shown is read as done", async () => {
  const t = await show({ vm: fromFixture() });
  assert.equal(t.screen.getAllByRole("img", { name: "Done" }).length, 3);
});

test("the planner picture is not a control: the button the agent is about to press cannot be tabbed to", async () => {
  const t = await show({ vm: fromFixture() });
  const frame = t.screen.getByRole("group", { name: "Agent browser" });
  const buttons = [...frame.querySelectorAll("button")].map(
    (b) => b.textContent,
  );
  assert.deepEqual(buttons, ["Take over", "Pause"]);
});
