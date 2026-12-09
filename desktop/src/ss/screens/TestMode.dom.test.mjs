// DOM tests for the Test mode panel (jsdom + @testing-library/react). Each named interaction fails if its wiring is removed:
// on is immediate, off asks first, the dialog's two buttons and Escape, the per-agent switches (markup and behaviour),
// and the dialog never outlives the state it asks about.
import assert from "node:assert/strict";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

before(() => {
  Object.assign(globalThis, {
    document: dom.window.document,
    window: dom.window,
    HTMLElement: dom.window.HTMLElement,
    Node: dom.window.Node,
    KeyboardEvent: dom.window.KeyboardEvent,
    MouseEvent: dom.window.MouseEvent,
    IS_REACT_ACT_ENVIRONMENT: true,
  });
});

afterEach(async () => {
  const { cleanup } = await import("@testing-library/react");
  cleanup();
});

after(() => dom.window.close());

const AGENTS = [
  { id: "messenger", name: "Messenger", testMode: false },
  { id: "scout", name: "Scout", testMode: true },
];

async function draw(vm, handlers = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { TestModeScreen } = await import("./TestMode.tsx");
  const view = rtl.render(createElement(TestModeScreen, { vm, ...handlers }));
  const rerender = (next) =>
    view.rerender(createElement(TestModeScreen, { vm: next, ...handlers }));
  return { ...rtl, rerender };
}

const recorder = () => {
  const calls = [];
  return { calls, fn: (...args) => calls.push(args) };
};

test("turning the global switch on calls onChange(true) at once, with no dialog", async () => {
  const on = recorder();
  const { screen, fireEvent } = await draw(
    { global: false },
    { onChange: on.fn },
  );
  fireEvent.click(screen.getByRole("switch", { name: "On or off" }));
  assert.deepEqual(on.calls, [[true]]);
  assert.equal(screen.queryByRole("dialog"), null);
});

test("turning it off opens the confirm first and does not call onChange yet", async () => {
  const on = recorder();
  const { screen, fireEvent } = await draw(
    { global: true },
    { onChange: on.fn },
  );
  fireEvent.click(screen.getByRole("switch", { name: "On or off" }));
  const dialog = screen.getByRole("dialog");
  assert.match(dialog.textContent, /Turn test mode off\?/);
  assert.match(
    dialog.textContent,
    /Agents will send, charge and publish for real\./,
  );
  assert.deepEqual(on.calls, []);
});

test("confirming turns it off: onChange(false) once, dialog gone", async () => {
  const on = recorder();
  const { screen, fireEvent } = await draw(
    { global: true },
    { onChange: on.fn },
  );
  fireEvent.click(screen.getByRole("switch", { name: "On or off" }));
  fireEvent.click(screen.getByRole("button", { name: "Turn it off" }));
  assert.deepEqual(on.calls, [[false]]);
  assert.equal(screen.queryByRole("dialog"), null);
});

test("keeping it on, or pressing Escape, closes the dialog and emits nothing", async () => {
  const on = recorder();
  const { screen, fireEvent } = await draw(
    { global: true },
    { onChange: on.fn },
  );
  fireEvent.click(screen.getByRole("switch", { name: "On or off" }));
  fireEvent.click(screen.getByRole("button", { name: "Keep test mode on" }));
  assert.equal(screen.queryByRole("dialog"), null);
  fireEvent.click(screen.getByRole("switch", { name: "On or off" }));
  fireEvent.keyDown(document, { key: "Escape" });
  assert.equal(screen.queryByRole("dialog"), null);
  assert.deepEqual(on.calls, []);
});

test("the banner follows the view model", async () => {
  const off = await draw({ global: false });
  assert.ok(off.screen.getByRole("link", { name: "Test mode is off" }));
  off.cleanup();
  const on = await draw({ global: true });
  assert.ok(on.screen.getByRole("link", { name: "Test mode is on" }));
  assert.equal(
    on.screen.queryByRole("link", { name: "Test mode is off" }),
    null,
  );
});

test("per-agent switches: one row and one switch per agent, each showing its own state", async () => {
  const { screen } = await draw({ global: false, agents: AGENTS });
  const messenger = screen.getByRole("switch", {
    name: "Test mode for Messenger",
  });
  const scout = screen.getByRole("switch", { name: "Test mode for Scout" });
  assert.equal(messenger.getAttribute("aria-checked"), "false");
  assert.equal(scout.getAttribute("aria-checked"), "true");
  assert.ok(screen.getByText("Messenger"));
  assert.ok(screen.getByText("Scout"));
});

test("no agent rows when the view model has no agents (the drawn board)", async () => {
  const { screen } = await draw({ global: false });
  assert.equal(screen.getAllByRole("switch").length, 1);
});

test("an agent switch on calls onAgentChange(id, true) at once; off asks first, with that agent's name", async () => {
  const agent = recorder();
  const { screen, fireEvent } = await draw(
    { global: false, agents: AGENTS },
    { onAgentChange: agent.fn },
  );
  fireEvent.click(
    screen.getByRole("switch", { name: "Test mode for Messenger" }),
  );
  assert.deepEqual(agent.calls, [["messenger", true]]);
  assert.equal(screen.queryByRole("dialog"), null);

  fireEvent.click(screen.getByRole("switch", { name: "Test mode for Scout" }));
  const dialog = screen.getByRole("dialog");
  assert.match(dialog.textContent, /Turn test mode off for Scout\?/);
  assert.match(
    dialog.textContent,
    /Scout will send, charge and publish for real\./,
  );
  assert.equal(agent.calls.length, 1);
  fireEvent.click(screen.getByRole("button", { name: "Turn it off" }));
  assert.deepEqual(agent.calls, [
    ["messenger", true],
    ["scout", false],
  ]);
});

test("an agent's confirm never touches the global switch", async () => {
  const on = recorder();
  const agent = recorder();
  const { screen, fireEvent } = await draw(
    { global: true, agents: AGENTS },
    { onChange: on.fn, onAgentChange: agent.fn },
  );
  fireEvent.click(screen.getByRole("switch", { name: "Test mode for Scout" }));
  fireEvent.click(screen.getByRole("button", { name: "Turn it off" }));
  assert.deepEqual(on.calls, []);
  assert.deepEqual(agent.calls, [["scout", false]]);
});

test("the dialog closes if the switch it asks about already turned off, and confirming emits nothing", async () => {
  const on = recorder();
  const { screen, fireEvent, rerender } = await draw(
    { global: true },
    { onChange: on.fn },
  );
  fireEvent.click(screen.getByRole("switch", { name: "On or off" }));
  assert.ok(screen.getByRole("dialog"));
  rerender({ global: false });
  assert.equal(screen.queryByRole("dialog"), null);
  // Turned back on later: the old question does not come back by itself.
  rerender({ global: true });
  assert.equal(screen.queryByRole("dialog"), null);
  assert.deepEqual(on.calls, []);
});

test("the dialog closes if its agent leaves the list: no id that is no longer on screen is emitted", async () => {
  const agent = recorder();
  const { screen, fireEvent, rerender } = await draw(
    { global: false, agents: AGENTS },
    { onAgentChange: agent.fn },
  );
  fireEvent.click(screen.getByRole("switch", { name: "Test mode for Scout" }));
  assert.ok(screen.getByRole("dialog"));
  rerender({ global: false, agents: [AGENTS[0]] });
  assert.equal(screen.queryByRole("dialog"), null);
  assert.deepEqual(agent.calls, []);
});

test("the agent dialog tells the truth while global test mode is on", async () => {
  const agent = recorder();
  const { screen, fireEvent } = await draw(
    { global: true, agents: AGENTS },
    { onAgentChange: agent.fn },
  );
  fireEvent.click(screen.getByRole("switch", { name: "Test mode for Scout" }));
  const text = screen.getByRole("dialog").textContent;
  assert.match(
    text,
    /Scout stays in test mode while test mode is on for all agents\./,
  );
  assert.doesNotMatch(text, /send, charge and publish for real/);
});

test("a press on the overlay closes the dialog and emits nothing", async () => {
  const on = recorder();
  const { screen, fireEvent } = await draw(
    { global: true },
    { onChange: on.fn },
  );
  fireEvent.click(screen.getByRole("switch", { name: "On or off" }));
  fireEvent.mouseDown(document.querySelector(".ss-modal-layer"));
  assert.equal(screen.queryByRole("dialog"), null);
  assert.deepEqual(on.calls, []);
});
