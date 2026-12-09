// P6-T09: the Browser approvals screen. The look is checked by the board pixel check
// (pnpm -C desktop test:screens --grep BrowserApprovals); this is what the screen promises and what a person does.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";
import { splitMinutes } from "./ApprovalsScreen.vm.ts";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});
const fixture = JSON.parse(
  readFileSync(
    fileURLToPath(
      new URL(
        "../../../../../ui-refs/fixtures/admin/BrowserApprovals.json",
        import.meta.url,
      ),
    ),
    "utf8",
  ),
);
const fromFixture = () => structuredClone(fixture);
const FIVE = [
  "appr-royal",
  "appr-sbu",
  "appr-nomsa",
  "appr-thandi",
  "appr-khaya",
];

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
  const { ApprovalsScreen } = await import("./ApprovalsScreen.tsx");
  const view = rtl.render(createElement(ApprovalsScreen, props));
  const rerender = (next) =>
    view.rerender(createElement(ApprovalsScreen, next));
  return { ...rtl, container: view.container, rerender };
}
const deferred = () => {
  let resolve;
  let reject;
  const promise = new Promise((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
};

test("approvals stats as drawn", () => {
  assert.deepEqual(fromFixture().stats, {
    waiting: 16,
    posts: 15,
    clients: 5,
    oldestMinutes: 20,
    approvedNoChangePercent: 96,
  });
});

test("minutes split into hours and minutes", () => {
  assert.deepEqual(splitMinutes(20), { hours: 0, minutes: 20 });
  assert.deepEqual(splitMinutes(65), { hours: 1, minutes: 5 });
  assert.deepEqual(splitMinutes(-3), { hours: 0, minutes: 0 });
});

test("the four figures read as drawn", async () => {
  const t = await show({ vm: fromFixture() });
  const text = t.container.textContent;
  for (const word of [
    "Waiting for you16",
    "Posts for next week155 clients, 3 each",
    "Oldest20 min",
    "Approved with no change96%Last 30 days",
  ]) {
    assert.ok(text.includes(word), `${word} in ${text}`);
  }
});

test("the oldest wait is worded in hours past an hour", async () => {
  const vm = fromFixture();
  vm.stats.oldestMinutes = 125;
  const t = await show({ vm });
  assert.ok(t.screen.getByText("2 h 5 min"));
});

test("approve all calls once with the 5 client approval ids and is busy until the work settles", async () => {
  const calls = [];
  const pending = deferred();
  const t = await show({
    vm: fromFixture(),
    onApproveAll: (ids) => {
      calls.push(ids);
      return pending.promise;
    },
  });
  const button = () =>
    t.screen.getByRole("button", { name: "Approve the 15 posts" });
  t.fireEvent.click(button());
  assert.deepEqual(calls, [FIVE]);
  // The button is busy: a second click sends nothing.
  assert.equal(button().getAttribute("aria-busy"), "true");
  t.fireEvent.click(button());
  assert.equal(calls.length, 1);
  await t.act(async () => {
    pending.resolve();
    await pending.promise;
  });
  assert.equal(button().getAttribute("aria-busy"), null);
  t.fireEvent.click(button());
  assert.equal(calls.length, 2);
});

test("ticking a client while a batch is pending does not free the button", async () => {
  const calls = [];
  const pending = deferred();
  const t = await show({
    vm: fromFixture(),
    onApproveAll: (ids) => {
      calls.push(ids);
      return pending.promise;
    },
  });
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Approve the 15 posts" }),
  );
  t.fireEvent.click(
    t.screen.getByRole("checkbox", { name: "Include Khaya Locksmith" }),
  );
  const button = t.screen.getByRole("button", { name: "Approve the 12 posts" });
  assert.equal(button.getAttribute("aria-busy"), "true");
  t.fireEvent.click(button);
  assert.equal(calls.length, 1);
});

const FAILED = "That did not go through. Try again.";

// The hook logs every failure; a test that makes one catches the log here and puts console.error back after.
const realConsoleError = console.error;
afterEach(() => {
  console.error = realConsoleError;
});
function captureErrors() {
  const calls = [];
  console.error = (...args) => calls.push(args);
  return calls;
}

test("a callback that throws frees the button and says so, until the next attempt", async () => {
  const logged = captureErrors();
  let calls = 0;
  const boom = new Error("boom");
  const t = await show({
    vm: fromFixture(),
    onApproveAll: () => {
      calls += 1;
      if (calls === 1) throw boom;
    },
  });
  const button = () =>
    t.screen.getByRole("button", { name: "Approve the 15 posts" });
  t.fireEvent.click(button());
  assert.equal(calls, 1);
  assert.deepEqual(logged, [["Approve all failed", boom]]);
  assert.equal(t.screen.getByRole("alert").textContent.includes(FAILED), true);
  assert.equal(button().getAttribute("aria-busy"), null);
  // The next attempt clears the message; it went through this time.
  t.fireEvent.click(button());
  assert.equal(calls, 2);
  assert.equal(t.screen.queryByRole("alert"), null);
});

test("a rejected approve all says so, logs it, frees the button, and the message goes when the next attempt starts", async () => {
  const logged = captureErrors();
  const pending = [];
  const t = await show({
    vm: fromFixture(),
    onApproveAll: () => {
      const d = deferred();
      pending.push(d);
      return d.promise;
    },
  });
  const button = () =>
    t.screen.getByRole("button", { name: "Approve the 15 posts" });
  t.fireEvent.click(button());
  assert.equal(t.screen.queryByRole("alert"), null);
  const no = new Error("no");
  await t.act(async () => {
    pending[0].reject(no);
    await pending[0].promise.catch(() => {});
  });
  assert.deepEqual(logged, [["Approve all failed", no]]);
  assert.ok(t.screen.getByRole("alert").textContent.includes(FAILED));
  assert.equal(button().getAttribute("aria-busy"), null);
  t.fireEvent.click(button());
  assert.equal(pending.length, 2);
  assert.equal(t.screen.queryByRole("alert"), null);
});

test("a callback that returns nothing leaves the button free at once", async () => {
  const calls = [];
  const t = await show({
    vm: fromFixture(),
    onApproveAll: (ids) => {
      calls.push(ids);
    },
  });
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Approve the 15 posts" }),
  );
  assert.equal(
    t.screen
      .getByRole("button", { name: "Approve the 15 posts" })
      .getAttribute("aria-busy"),
    null,
  );
});

test("a rejected approve all frees the button so it can be sent again", async () => {
  captureErrors();
  const pending = [];
  const t = await show({
    vm: fromFixture(),
    onApproveAll: () => {
      const d = deferred();
      pending.push(d);
      return d.promise;
    },
  });
  const click = () =>
    t.fireEvent.click(
      t.screen.getByRole("button", { name: "Approve the 15 posts" }),
    );
  click();
  click();
  assert.equal(pending.length, 1);
  await t.act(async () => {
    pending[0].reject(new Error("no"));
    await pending[0].promise.catch(() => {});
  });
  click();
  assert.equal(pending.length, 2);
});

test("un-ticking a client leaves it out of approve all and out of the count", async () => {
  const calls = [];
  const t = await show({
    vm: fromFixture(),
    onApproveAll: (ids) => calls.push(ids),
  });
  t.fireEvent.click(
    t.screen.getByRole("checkbox", { name: "Include Khaya Locksmith" }),
  );
  assert.equal(
    t.screen
      .getByRole("checkbox", { name: "Include Khaya Locksmith" })
      .getAttribute("aria-checked"),
    "false",
  );
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Approve the 12 posts" }),
  );
  assert.deepEqual(calls, [FIVE.slice(0, 4)]);
});

test("with nothing ticked approve all cannot be sent", async () => {
  const calls = [];
  const t = await show({
    vm: fromFixture(),
    onApproveAll: (ids) => calls.push(ids),
  });
  for (const client of [
    "Royal Funeral Services",
    "Sbu's Car Wash",
    "Nomsa Beauty",
    "Mama Thandi's Kitchen",
    "Khaya Locksmith",
  ]) {
    t.fireEvent.click(
      t.screen.getByRole("checkbox", { name: `Include ${client}` }),
    );
  }
  const button = t.screen.getByRole("button", { name: "Approve the 0 posts" });
  assert.equal(button.getAttribute("aria-disabled"), "true");
  t.fireEvent.click(button);
  assert.deepEqual(calls, []);
});

test("a client that leaves the list is not sent, and its un-tick does not hide a new one", async () => {
  const calls = [];
  const vm = fromFixture();
  const t = await show({ vm, onApproveAll: (ids) => calls.push(ids) });
  t.fireEvent.click(
    t.screen.getByRole("checkbox", { name: "Include Khaya Locksmith" }),
  );
  const next = fromFixture();
  next.groups[0].cards = next.groups[0].cards.filter(
    (c) => c.id !== "appr-royal",
  );
  t.rerender({ vm: next, onApproveAll: (ids) => calls.push(ids) });
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Approve the 9 posts" }),
  );
  assert.deepEqual(calls, [["appr-sbu", "appr-nomsa", "appr-thandi"]]);
});

test("Look and Approve on a client name the client and report its approval id", async () => {
  const looked = [];
  const approved = [];
  const t = await show({
    vm: fromFixture(),
    onLook: (id) => looked.push(id),
    onApprove: (id) => approved.push(id),
  });
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Look at Nomsa Beauty" }),
  );
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Approve for Sbu's Car Wash" }),
  );
  assert.deepEqual(looked, ["appr-nomsa"]);
  assert.deepEqual(approved, ["appr-sbu"]);
});

test("the review reply: Approve, Edit and Ask first report the review's approval id", async () => {
  const calls = [];
  const rec = (name) => (id) => calls.push([name, id]);
  const t = await show({
    vm: fromFixture(),
    onApprove: rec("approve"),
    onEdit: rec("edit"),
    onAskFirst: rec("ask"),
  });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Edit" }));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Ask Sbu first" }));
  // The review reply says whose reply it approves, as each client's Approve says who it is for.
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Approve reply for Sbu's Car Wash" }),
  );
  assert.deepEqual(calls, [
    ["edit", "appr-review-sbu"],
    ["ask", "appr-review-sbu"],
    ["approve", "appr-review-sbu"],
  ]);
});

test("the review and its reply are read with who said them", async () => {
  const t = await show({ vm: fromFixture() });
  assert.ok(t.screen.getByText(/Lindiwe, 4 stars, for Sbu's Car Wash/));
  assert.ok(t.screen.getByText(/Reply, as Sbu's Car Wash/));
});

test("two clicks before the screen has redrawn still send once", async () => {
  const calls = [];
  const pending = deferred();
  const t = await show({
    vm: fromFixture(),
    onApproveAll: (ids) => {
      calls.push(ids);
      return pending.promise;
    },
  });
  const button = t.screen.getByRole("button", { name: "Approve the 15 posts" });
  t.act(() => {
    button.click();
    button.click();
  });
  assert.equal(calls.length, 1);
});
