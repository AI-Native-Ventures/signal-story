// P6-T10: the agent stopped screen. The look is checked by the board pixel check
// (pnpm -C desktop test:screens --grep AgentProblem); this is what the screen promises and what a person does.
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
        "../../../../../ui-refs/fixtures/admin/AgentProblem.json",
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
  const { ProblemScreen } = await import("./ProblemScreen.tsx");
  const view = rtl.render(createElement(ProblemScreen, props));
  const rerender = (next) => view.rerender(createElement(ProblemScreen, next));
  return { ...rtl, container: view.container, rerender };
}

test("problem screen", () => {
  const vm = fromFixture();
  assert.deepEqual(
    [vm.agent, vm.since, vm.waitingBecause],
    ["designer", "Today, 10:12", "2 clients going live"],
  );
});

test("it says who stopped, why, since when and what else runs", async () => {
  const t = await show({ vm: fromFixture() });
  assert.ok(t.screen.getByRole("heading", { name: "Designer has stopped" }));
  const text = t.container.textContent;
  for (const line of [
    "The domain registrar asked Signal Story to sign in again, so Designer cannot connect website addresses.",
    "SinceToday, 10:12",
    "Waiting because of it2 clients going live",
    "Everything elseStill running",
  ]) {
    assert.ok(text.includes(line), line);
  }
});

test("Remind me in an hour reports once", async () => {
  let reminded = 0;
  const t = await show({
    vm: fromFixture(),
    onRemind: () => {
      reminded += 1;
    },
  });
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Remind me in an hour" }),
  );
  assert.equal(reminded, 1);
});

test("Sign in to the registrar is a link; a plain click reports, a modified click is left to the browser", async () => {
  const fixed = [];
  const t = await show({
    vm: fromFixture(),
    onFix: (event) => fixed.push(event.type),
  });
  const link = t.screen.getByRole("link", { name: "Sign in to the registrar" });
  assert.equal(link.getAttribute("href"), "#connections");
  t.fireEvent.click(link);
  t.fireEvent.click(link, { ctrlKey: true });
  t.fireEvent.click(link, { metaKey: true });
  assert.deepEqual(fixed, ["click"]);
});

test("the agent's picture is not read out a second time", async () => {
  const t = await show({ vm: fromFixture() });
  assert.equal(t.screen.queryAllByRole("img").length, 0);
});

test("the nav shows the count of people needed", async () => {
  const t = await show({ vm: fromFixture() });
  assert.ok(t.screen.getByRole("link", { name: "Needs a person, 5" }));
});

test("a double click on Remind me in an hour reminds once", async () => {
  let calls = 0;
  let release;
  const pending = new Promise((res) => {
    release = res;
  });
  const t = await show({
    vm: fromFixture(),
    onRemind: () => {
      calls += 1;
      return pending;
    },
  });
  const button = () =>
    t.screen.getByRole("button", { name: "Remind me in an hour" });
  t.fireEvent.click(button());
  t.fireEvent.click(button());
  assert.equal(calls, 1);
  await t.act(async () => {
    release();
    await pending;
  });
  t.fireEvent.click(button());
  assert.equal(calls, 2);
});

test("the fix button's words and address come from the view model", async () => {
  const vm = fromFixture();
  vm.fix = { label: "Sign in to Meta", href: "#connections/meta" };
  const t = await show({ vm });
  const link = t.screen.getByRole("link", { name: "Sign in to Meta" });
  assert.equal(link.getAttribute("href"), "#connections/meta");
  assert.equal(
    t.screen.queryByRole("link", { name: "Sign in to the registrar" }),
    null,
  );
});

test("a failed Remind me in an hour says so and logs it", async () => {
  const logged = captureErrors();
  const no = new Error("no");
  const t = await show({
    vm: fromFixture(),
    onRemind: () => Promise.reject(no),
  });
  await t.act(async () => {
    t.fireEvent.click(
      t.screen.getByRole("button", { name: "Remind me in an hour" }),
    );
  });
  assert.deepEqual(logged, [["Remind failed", no]]);
  assert.ok(
    t.screen
      .getByRole("alert")
      .textContent.includes("That did not go through. Try again."),
  );
});

const realConsoleError = console.error;
afterEach(() => {
  console.error = realConsoleError;
});
function captureErrors() {
  const calls = [];
  console.error = (...args) => calls.push(args);
  return calls;
}
