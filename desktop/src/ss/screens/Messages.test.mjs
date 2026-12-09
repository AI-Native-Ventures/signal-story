// Behaviour of the Messages screen: the tabs, the chat list, the notice lines, the composer and the thread buttons.
// The look is checked by the board pixel check (pnpm -C desktop test:screens --grep Messages); this is what a person
// does. Each interaction is a DOM test, so removing the wiring from the screen fails it.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";

import { JSDOM } from "jsdom";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});
const here = (path) => fileURLToPath(new URL(path, import.meta.url));
const fixture = JSON.parse(
  readFileSync(
    here("../../../../ui-refs/fixtures/admin/Messages.json"),
    "utf8",
  ),
);
const tokens = readFileSync(
  here("../../../../packages/ui/src/tokens/tokens.css"),
  "utf8",
);
const vm = (change = {}) => ({ ...structuredClone(fixture), ...change });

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

async function draw(props) {
  const { createElement } = await import("react");
  const { render } = await import("@testing-library/react");
  const { MessagesScreen } = await import("./Messages.tsx");
  const view = render(createElement(MessagesScreen, props));
  return {
    ...view,
    // Draw the same screen again with new props (the data changed), keeping React's state.
    redraw: (next) => view.rerender(createElement(MessagesScreen, next)),
  };
}

const tools = () => import("@testing-library/react");

test("tabs: Needs you 2, Agents answering 14, With entrepreneurs 5, Quiet 31, and the open one is pressed", async () => {
  const { screen } = await tools();
  await draw({ vm: vm() });
  const names = [
    ["Needs you", 2],
    ["Agents answering", 14],
    ["With entrepreneurs", 5],
    ["Quiet", 31],
  ].map(([l, n]) => new RegExp(`^${l}\\s*${n}$`));
  for (const name of names) {
    assert.ok(screen.getByRole("button", { name }), name);
  }
  assert.equal(
    screen
      .getByRole("button", { name: /^With entrepreneurs\s*5$/ })
      .getAttribute("aria-pressed"),
    "true",
  );
  assert.equal(
    screen
      .getByRole("button", { name: /^Quiet\s*31$/ })
      .getAttribute("aria-pressed"),
    "false",
  );
});

test("tabs: pressing a tab calls onTab with its key", async () => {
  const { screen, fireEvent } = await tools();
  const calls = [];
  await draw({ vm: vm(), onTab: (key) => calls.push(key) });
  fireEvent.click(
    screen.getByRole("button", { name: /^Agents answering\s*14$/ }),
  );
  fireEvent.click(screen.getByRole("button", { name: /^Quiet\s*31$/ }));
  assert.deepEqual(calls, ["agentsAnswering", "quiet"]);
});

test("chat list: opening a chat calls onOpenThread with its id, and the open chat is the current one", async () => {
  const { screen, fireEvent } = await tools();
  const opened = [];
  await draw({ vm: vm(), onOpenThread: (id) => opened.push(id) });
  const current = screen
    .getAllByRole("link")
    .filter((a) => a.getAttribute("aria-current") === "true");
  assert.equal(current.length, 1);
  assert.match(current[0].textContent, /Corner Bakery/);
  fireEvent.click(screen.getByRole("link", { name: /Nomsa Beauty/ }));
  assert.deepEqual(opened, ["nomsa-beauty"]);
});

test("chat list: the current chat follows the data, it is not remembered from the first draw", async () => {
  const { screen } = await tools();
  const first = vm();
  const view = await draw({ vm: first });
  const next = vm();
  next.thread.id = "jozi-tiles";
  next.thread.name = "Jozi Tiles";
  view.redraw({ vm: next });
  const current = screen
    .getAllByRole("link")
    .filter((a) => a.getAttribute("aria-current") === "true");
  assert.equal(current.length, 1);
  assert.match(current[0].textContent, /Jozi Tiles/);
});

test("notice_rows: a WhatsApp notice is a line, not a bubble, and says how it went", async () => {
  const { container } = await draw({ vm: vm() });
  const notices = [...container.querySelectorAll('[data-row="notice"]')].map(
    (el) => el.textContent,
  );
  assert.deepEqual(notices, [
    "WhatsApp notice sent. Not opened for 3 days.",
    "WhatsApp notice sent. Opened after 4 minutes.",
  ]);
  const bubbles = [...container.querySelectorAll('[data-row="bubble"]')].map(
    (el) => el.textContent,
  );
  assert.equal(bubbles.length, 7);
  assert.equal(
    bubbles.some((text) => text.includes("WhatsApp notice sent")),
    false,
  );
});

test("notice_rows: one day and one minute are not plural", async () => {
  const { container } = await draw({
    vm: (() => {
      const v = vm();
      v.thread.groups[1].rows[1].outcome = { state: "notOpened", forDays: 1 };
      v.thread.groups[2].rows[1].outcome = { state: "opened", afterMinutes: 1 };
      return v;
    })(),
  });
  const notices = [...container.querySelectorAll('[data-row="notice"]')].map(
    (el) => el.textContent,
  );
  assert.deepEqual(notices, [
    "WhatsApp notice sent. Not opened for 1 day.",
    "WhatsApp notice sent. Opened after 1 minute.",
  ]);
});

test("bubbles keep the board's corners: 4 14 14 14 for received, 14 4 14 14 for sent", async () => {
  const { container } = await draw({ vm: vm() });
  const style = (from) =>
    container
      .querySelector(`[data-row="bubble"][data-from="${from}"]`)
      .getAttribute("style");
  assert.match(
    style("them"),
    /border-radius:\s*var\(--ss-radius-bubble-left-admin\)/,
  );
  assert.match(
    style("me"),
    /border-radius:\s*var\(--ss-radius-bubble-right-admin\)/,
  );
  assert.match(
    tokens,
    /--ss-radius-bubble-left-admin:\s*0\.25rem 0\.875rem 0\.875rem 0\.875rem;/,
  );
  assert.match(
    tokens,
    /--ss-radius-bubble-right-admin:\s*0\.875rem 0\.25rem 0\.875rem 0\.875rem;/,
  );
});

test("composer: Send with an empty or blank box sends nothing", async () => {
  const { screen, fireEvent } = await tools();
  const sent = [];
  await draw({ vm: vm(), onSend: (body) => sent.push(body) });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  fireEvent.change(screen.getByLabelText("Message"), {
    target: { value: "   " },
  });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  assert.deepEqual(sent, []);
});

test("composer: Send emits onSend(body) once, empties the box, and a second press sends nothing", async () => {
  const { screen, fireEvent } = await tools();
  const sent = [];
  await draw({ vm: vm(), onSend: (body) => sent.push(body) });
  const box = screen.getByLabelText("Message");
  assert.equal(box.getAttribute("placeholder"), "Write as Signal Story");
  fireEvent.change(box, {
    target: { value: "Thanks, I will check the prices." },
  });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  assert.deepEqual(sent, ["Thanks, I will check the prices."]);
  assert.equal(box.value, "");
});

test("composer: a draft stays with its chat, another chat starts with an empty box", async () => {
  const { screen, fireEvent } = await tools();
  const view = await draw({ vm: vm() });
  fireEvent.change(screen.getByLabelText("Message"), {
    target: { value: "half a thought" },
  });
  const next = vm();
  next.thread.id = "jozi-tiles";
  next.thread.name = "Jozi Tiles";
  view.redraw({ vm: next });
  assert.equal(screen.getByLabelText("Message").value, "");
});

test("Take over shows only when the chat can be taken over, and calls onTakeOver", async () => {
  const { screen, fireEvent } = await tools();
  let taken = 0;
  const view = await draw({ vm: vm(), onTakeOver: () => taken++ });
  fireEvent.click(screen.getByRole("button", { name: "Take over" }));
  assert.equal(taken, 1);
  view.redraw({ vm: vm({ canTakeOver: false }), onTakeOver: () => taken++ });
  assert.equal(
    screen.queryByRole("button", { name: "Take over" }) === null,
    true,
    "Take over is gone",
  );
});

test("Open lead and All campaigns call their callbacks", async () => {
  const { screen, fireEvent } = await tools();
  const calls = [];
  await draw({
    vm: vm(),
    onOpenLead: () => calls.push("lead"),
    onOpenCampaigns: () => calls.push("campaigns"),
  });
  fireEvent.click(screen.getByRole("button", { name: "Open lead" }));
  fireEvent.click(screen.getByRole("button", { name: "All campaigns" }));
  assert.deepEqual(calls, ["lead", "campaigns"]);
});

test("no chat open: the list and the notices card stay, the thread and its facts are gone", async () => {
  const { screen } = await tools();
  const v = vm();
  delete v.thread;
  await draw({ vm: v });
  assert.ok(screen.getByRole("link", { name: /Nomsa Beauty/ }));
  assert.ok(screen.getByText("WhatsApp notices"));
  assert.equal(screen.queryByText("This chat") === null, true, "no facts card");
  assert.equal(
    screen.queryByLabelText("Message") === null,
    true,
    "no composer",
  );
});

test("the owner's number and em-dashes never reach the page", async () => {
  const { container } = await draw({ vm: vm() });
  assert.equal(container.innerHTML.includes(fixture.thread.ownerNumber), false);
  assert.equal(container.textContent.includes(String.fromCharCode(0x2014)), false);
});
