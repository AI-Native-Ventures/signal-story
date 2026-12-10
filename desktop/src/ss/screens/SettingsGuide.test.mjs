// admin/SettingsGuide (P5-T21): steps and topics from the model, the switches saved in one batch through the shared settings form.
// admin/Payouts (P5-T19): totals from the run, never summed on screen; the approve button through its states (not ready, ready,
// approved, paid); a person with no bank; who may approve; the statement; earlier runs.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});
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

const fixtures = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../../../../ui-refs/fixtures/admin",
);
const fixture = () =>
  JSON.parse(readFileSync(path.join(fixtures, "SettingsGuide.json"), "utf8"));
const flush = async () => {
  const { act } = await import("@testing-library/react");
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
};
const click = async (el) => {
  const { act, fireEvent } = await import("@testing-library/react");
  await act(async () => {
    fireEvent.click(el);
  });
};
async function show(props = {}, vm = fixture()) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { SettingsGuideScreen } = await import("./SettingsGuide.tsx");
  rtl.render(createElement(SettingsGuideScreen, { vm, ...props }));
  return rtl.screen;
}
const editing = () => ({ ...fixture(), unsaved: false });
const mustPass = (view, step) =>
  view.getByRole("switch", { name: `Must pass ${step}` });

test("five steps in the ui-refs board order (R109: not the portal order) with their details, and Must pass on for all", async () => {
  const view = await show();
  const titles = [
    "What we sell and what it costs",
    "How a call goes",
    "How you earn",
    "Quiz",
    "Practice call",
  ];
  const at = titles.map((x) => view.getByText(x));
  for (let i = 1; i < at.length; i++)
    assert.ok(
      at[i - 1].compareDocumentPosition(at[i]) &
        document.defaultView.Node.DOCUMENT_POSITION_FOLLOWING,
      "in order",
    );
  for (const d of [
    "Lesson, 3 minutes",
    "Lesson, 4 minutes",
    "Lesson, 2 minutes",
    "8 questions, pass at 6",
    "An agent plays the owner",
  ])
    assert.ok(view.getByText(d), d);
  for (const x of titles)
    assert.equal(
      mustPass(view, x).getAttribute("aria-pressed") ??
        mustPass(view, x).getAttribute("aria-checked"),
      "true",
      x,
    );
});

test("seven topics show their Opens from labels", async () => {
  const view = await show();
  for (const [topic, from] of [
    ["Your calls for today", "Calls"],
    ["Reading a call brief", "Call brief"],
    ["After the call: what to record", "Call result"],
    ["Bringing in your own business", "My link"],
    ["Looking after a client", "My clients"],
    ["Your earnings and payday", "Earnings"],
    ["What you must never do", "Every screen"],
  ]) {
    const row = view.getByText(topic).parentElement;
    assert.ok(row.textContent.includes(from), `${topic} opens from ${from}`);
  }
  assert.ok(view.getByText("Opens from"));
});

test("toggling Must pass on Quiz sends training.must_pass.quiz in the one batch", async () => {
  const saves = [];
  const view = await show({
    vm: editing(),
    onSave: (changes) => {
      saves.push(changes);
    },
  });
  await click(mustPass(view, "Quiz"));
  await click(
    view.getByRole("switch", {
      name: "Walk them through each screen the first time",
    }),
  );
  await click(view.getByText("Save changes"));
  await flush();
  assert.equal(saves.length, 1);
  assert.deepEqual(saves[0], [
    { key: "training.must_pass.quiz", value: false },
    { key: "guide.walk_through", value: false },
  ]);
});

test("Undo puts the switches back and the bar away", async () => {
  const view = await show({ vm: editing() });
  await click(mustPass(view, "Quiz"));
  assert.ok(view.getByText("Save changes"));
  await click(view.getByText("Undo"));
  assert.equal(view.queryByText("Save changes"), null);
  assert.equal(
    mustPass(view, "Quiz").getAttribute("aria-checked") ??
      mustPass(view, "Quiz").getAttribute("aria-pressed"),
    "true",
  );
});

test("Edit, Add a lesson and Add a topic are drawn and open nothing", async () => {
  const view = await show();
  const before = document.body.innerHTML;
  for (const b of view.getAllByText("Edit")) await click(b);
  await click(view.getByText("Add a lesson"));
  await click(view.getByText("Add a topic"));
  assert.equal(document.body.innerHTML, before);
  assert.equal(view.getAllByText("Edit").length, 12);
});

test("a 403 on Save shows the page read only with no Save bar", async () => {
  const view = await show({
    vm: editing(),
    onSave: () =>
      Promise.reject(Object.assign(new Error("no"), { status: 403 })),
  });
  await click(mustPass(view, "Quiz"));
  await click(view.getByText("Save changes"));
  await flush();
  assert.equal(view.queryByText("Save changes"), null);
});

test("a person who may only look gets no bar and switches that do not change", async () => {
  const view = await show({ vm: { ...fixture(), readOnly: true } });
  assert.equal(view.queryByText("Save changes"), null);
  await click(mustPass(view, "Quiz"));
  assert.equal(view.queryByText("Save changes"), null);
});

test("each of the two guide switches sends its own key", async () => {
  const saves = [];
  const view = await show({
    vm: editing(),
    onChange: (change) => saves.push(change),
  });
  await click(
    view.getByRole("switch", {
      name: "Ask them to read again when a topic changes",
    }),
  );
  assert.deepEqual(saves.at(-1), {
    key: "guide.reread_on_change",
    value: false,
  });
  await click(
    view.getByRole("switch", {
      name: "Walk them through each screen the first time",
    }),
  );
  assert.deepEqual(saves.at(-1), { key: "guide.walk_through", value: false });
});
