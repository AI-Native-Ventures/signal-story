// P6-T10: the Browser hand-over screen. The look is checked by the board pixel check
// (pnpm -C desktop test:screens --grep BrowserHandoff); this is what the screen promises and what a person does.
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
        "../../../../../ui-refs/fixtures/admin/BrowserHandoff.json",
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
  const { HandoffScreen } = await import("./HandoffScreen.tsx");
  const view = rtl.render(createElement(HandoffScreen, props));
  const rerender = (next) => view.rerender(createElement(HandoffScreen, next));
  return { ...rtl, container: view.container, rerender };
}

test("hand-over copy as drawn", () => {
  const vm = fromFixture();
  assert.equal(vm.whileYouType.agentSees, "nothing");
  assert.equal(vm.pictures, "not_kept");
  assert.deepEqual(vm.alsoHandsOver, ["Signing in", "Robot checks", "Paying"]);
});

test("the screen says what the agent sees, what is kept and what waits", async () => {
  const t = await show({ vm: fromFixture() });
  const text = t.container.textContent;
  for (const line of [
    "Google wants a code from your phone",
    "While you typeSuccess sees nothing",
    "Pictures of this stepNot kept",
    "Waiting behind it2 review replies",
    "Your turn. Success has stepped away from this tab.",
  ]) {
    assert.ok(text.includes(line), line);
  }
  const also = t.screen.getByRole("heading", {
    name: "Also hands you the tab for",
  });
  assert.ok(also);
  const items = [...also.closest("section").querySelectorAll("li")].map(
    (li) => li.textContent,
  );
  assert.deepEqual(items, ["Signing in", "Robot checks", "Paying"]);
});

test("Hand back reports once, and Remind me in an hour reports once", async () => {
  const calls = [];
  const t = await show({
    vm: fromFixture(),
    onHandBack: () => calls.push("back"),
    onRemind: () => calls.push("remind"),
  });
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Hand back to Success" }),
  );
  assert.deepEqual(calls, ["back"]);
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Remind me in an hour" }),
  );
  assert.deepEqual(calls, ["back", "remind"]);
});

test("the page in the frame is one picture, never a live page: nothing in it can be focused or typed into", async () => {
  const t = await show({ vm: fromFixture() });
  const picture = t.screen.getByRole("img", {
    name: "Picture of the page on accounts.google.com",
  });
  assert.equal(
    picture.querySelectorAll("input, button, a, textarea, [tabindex]").length,
    0,
  );
  assert.ok(picture.textContent.includes("Check it is you"));
  assert.equal(
    t.container.querySelectorAll("iframe, webview, input").length,
    0,
  );
});

test("the agent named on the buttons and banner follows the view model", async () => {
  const vm = fromFixture();
  vm.agent = "designer";
  const t = await show({ vm });
  assert.ok(t.screen.getByRole("button", { name: "Hand back to Designer" }));
  assert.ok(t.container.textContent.includes("Designer sees nothing"));
});

const later = () => {
  let resolve;
  const promise = new Promise((res) => {
    resolve = res;
  });
  return { promise, resolve };
};

test("a double click on Hand back hands back once, and the button is free again when it settles", async () => {
  let calls = 0;
  const pending = later();
  const t = await show({
    vm: fromFixture(),
    onHandBack: () => {
      calls += 1;
      return pending.promise;
    },
  });
  const button = () =>
    t.screen.getByRole("button", { name: "Hand back to Success" });
  t.fireEvent.click(button());
  t.fireEvent.click(button());
  assert.equal(calls, 1);
  assert.equal(button().getAttribute("aria-busy"), "true");
  await t.act(async () => {
    pending.resolve();
    await pending.promise;
  });
  assert.equal(button().getAttribute("aria-busy"), null);
  t.fireEvent.click(button());
  assert.equal(calls, 2);
});

test("a double click on Remind me in an hour reminds once", async () => {
  let calls = 0;
  const pending = later();
  const t = await show({
    vm: fromFixture(),
    onRemind: () => {
      calls += 1;
      return pending.promise;
    },
  });
  const button = () =>
    t.screen.getByRole("button", { name: "Remind me in an hour" });
  t.fireEvent.click(button());
  t.fireEvent.click(button());
  assert.equal(calls, 1);
});

test("a failed hand back says so and logs it, and the message goes when the next attempt starts", async () => {
  const logged = captureErrors();
  let calls = 0;
  const no = new Error("no");
  const boom = new Error("boom");
  const t = await show({
    vm: fromFixture(),
    onHandBack: () => {
      calls += 1;
      if (calls === 1) return Promise.reject(no);
      if (calls === 2) throw boom;
      return undefined;
    },
  });
  const button = () =>
    t.screen.getByRole("button", { name: "Hand back to Success" });
  const FAILED = "That did not go through. Try again.";
  await t.act(async () => {
    t.fireEvent.click(button());
  });
  assert.ok(t.screen.getByRole("alert").textContent.includes(FAILED));
  assert.deepEqual(logged, [["Hand back failed", no]]);
  assert.equal(button().getAttribute("aria-busy"), null);
  // A throw is shown the same way.
  t.fireEvent.click(button());
  assert.equal(calls, 2);
  assert.deepEqual(logged.at(-1), ["Hand back failed", boom]);
  assert.ok(t.screen.getByRole("alert").textContent.includes(FAILED));
  t.fireEvent.click(button());
  assert.equal(calls, 3);
  assert.equal(t.screen.queryByRole("alert"), null);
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
