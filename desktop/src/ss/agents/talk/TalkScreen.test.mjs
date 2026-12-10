// P6-T48: talk to one agent. The thread and the two cards as drawn, sending (button, Enter, an empty field, a pending answer, a
// refused send), the quick answers, the scope chip, the panel on its own (the Campaign Conversation tab mounts it) and the header.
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
  "../../../../../ui-refs/fixtures/admin",
);
const fromFixture = (name) =>
  JSON.parse(readFileSync(path.join(fixtures, `${name}.json`), "utf8"));

async function show(props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { TalkScreen } = await import("./TalkScreen.tsx");
  const make = (p) =>
    createElement(TalkScreen, { vm: fromFixture("AgentChat"), ...props, ...p });
  const view = rtl.render(make({}));
  return { ...rtl, rerender: (p) => view.rerender(make(p)) };
}

const field = (t) => t.screen.getByRole("textbox", { name: "Message" });
const flush = () => new Promise((resolve) => setTimeout(resolve, 0));

test("thread as drawn", () => {
  const vm = fromFixture("AgentChat");
  assert.deepEqual(
    vm.messages.map((m) => m.from),
    ["you", "agent", "you", "agent"],
  );
  // The board draws the answers under the agent's last question (the fourth message), not under its first reply.
  assert.deepEqual(vm.messages[3].quickAnswers, [
    "Yes, make that a rule",
    "Only this time",
  ]);
  assert.equal(vm.messages[1].quickAnswers, undefined);
});

test("can see and cannot as drawn", () => {
  const vm = fromFixture("AgentChat");
  assert.deepEqual(vm.canSee, [
    { label: "Its instructions", value: "14" },
    { label: "Its last 29 jobs", value: "This week" },
    { label: "The job you have open", value: "Zodwa Hair Studio" },
  ]);
  assert.deepEqual(vm.cannot, [
    "Send anything from here",
    "Change its own limits",
  ]);
});

test("the thread is a named log with each sender named", async () => {
  const t = await show();
  const log = t.screen.getByRole("log", { name: "Conversation with Designer" });
  const text = log.textContent;
  assert.ok(text.includes("You: Why did you hold back Zodwa Hair Studio?"));
  assert.ok(text.includes("Designer: Two of the three photos"));
  assert.ok(text.includes("Use the ones from her Facebook page."));
  assert.equal(t.screen.queryByText("Thinking"), null);
});

test("the two cards list what it can see and what it cannot do", async () => {
  const t = await show();
  const see = t.screen.getByRole("region", { name: "It can see" });
  assert.ok(see.textContent.includes("Its last 29 jobs"));
  assert.ok(see.textContent.includes("This week"));
  assert.ok(see.textContent.includes("Zodwa Hair Studio"));
  const cannot = t.screen.getByRole("region", { name: "It cannot" });
  assert.ok(cannot.textContent.includes("Send anything from here"));
  assert.ok(cannot.textContent.includes("Change its own limits"));
});

test("quick answers are buttons in a named group and each reports its words", async () => {
  const answers = [];
  const t = await show({ onQuickAnswer: (a) => answers.push(a) });
  const group = t.screen.getByRole("group", { name: "Quick answers" });
  const buttons = t.within(group).getAllByRole("button");
  assert.deepEqual(
    buttons.map((b) => b.textContent),
    ["Yes, make that a rule", "Only this time"],
  );
  t.fireEvent.click(buttons[1]);
  assert.deepEqual(answers, ["Only this time"]);
});

test("a double press on a quick answer, or a press on both, sends once and holds the group while it is on its way", async () => {
  const answers = [];
  let release;
  const t = await show({
    onQuickAnswer: (a) => {
      answers.push(a);
      return new Promise((resolve) => {
        release = resolve;
      });
    },
  });
  const group = t.screen.getByRole("group", { name: "Quick answers" });
  const buttons = t.within(group).getAllByRole("button");
  t.fireEvent.click(buttons[1]);
  t.fireEvent.click(buttons[1]);
  t.fireEvent.click(buttons[0]);
  assert.deepEqual(answers, ["Only this time"]);
  assert.ok(buttons.every((b) => b.getAttribute("aria-disabled") === "true"));
  // Send waits as well: one thing goes at a time.
  t.fireEvent.change(field(t), { target: { value: "Hello" } });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Send" }));
  assert.deepEqual(answers, ["Only this time"]);
  await t.act(async () => {
    release();
    await flush();
  });
  assert.ok(buttons.every((b) => b.getAttribute("aria-disabled") !== "true"));
});

test("a refused quick answer says so and can be pressed again", async () => {
  const answers = [];
  const t = await show({
    onQuickAnswer: async (a) => {
      answers.push(a);
      if (answers.length === 1) throw new Error("offline");
    },
  });
  const press = () =>
    t.fireEvent.click(t.screen.getByRole("button", { name: "Only this time" }));
  press();
  const alert = await t.screen.findByRole("alert");
  assert.equal(alert.textContent, "That did not go through. Try again.");
  press();
  await flush();
  assert.deepEqual(answers, ["Only this time", "Only this time"]);
  assert.equal(t.screen.queryByRole("alert"), null);
});

test("a refused send keeps the failed words ahead of anything typed since", async () => {
  let reject;
  const t = await show({
    onSend: () =>
      new Promise((_, no) => {
        reject = no;
      }),
  });
  t.fireEvent.change(field(t), { target: { value: "First words" } });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Send" }));
  t.fireEvent.change(field(t), { target: { value: "and more" } });
  reject(new Error("offline"));
  await t.screen.findByRole("alert");
  assert.equal(field(t).value, "First words and more");
});

test("the Thinking line is outside the conversation log", async () => {
  const vm = fromFixture("AgentChat");
  vm.pending = true;
  const t = await show({ vm });
  const log = t.screen.getByRole("log", { name: "Conversation with Designer" });
  assert.ok(!log.contains(t.screen.getByRole("status")));
});

test("quick answers show only under the last message, from the agent, while it is not busy", async () => {
  const t = await show();
  const vm = fromFixture("AgentChat");
  // The person answered: the answers are gone.
  vm.messages.push({ from: "you", text: "Only this time" });
  t.rerender({ vm });
  assert.equal(t.screen.queryByRole("group", { name: "Quick answers" }), null);
  // A last agent message without answers draws none.
  const plain = fromFixture("AgentChat");
  delete plain.messages[3].quickAnswers;
  t.rerender({ vm: plain });
  assert.equal(t.screen.queryByRole("group", { name: "Quick answers" }), null);
  // Waiting for an answer: none.
  const busy = fromFixture("AgentChat");
  busy.pending = true;
  t.rerender({ vm: busy });
  assert.equal(t.screen.queryByRole("group", { name: "Quick answers" }), null);
});

test("Send reports the text, trimmed, and empties the field", async () => {
  const sent = [];
  const t = await show({ onSend: (text) => sent.push(text) });
  t.fireEvent.change(field(t), { target: { value: "  Why was it slow?  " } });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Send" }));
  assert.deepEqual(sent, ["Why was it slow?"]);
  assert.equal(field(t).value, "");
});

test("Enter sends, Shift+Enter and a composing Enter do not", async () => {
  const sent = [];
  const t = await show({ onSend: (text) => sent.push(text) });
  t.fireEvent.change(field(t), { target: { value: "Hello" } });
  t.fireEvent.keyDown(field(t), { key: "Enter", shiftKey: true });
  t.fireEvent.keyDown(field(t), { key: "Enter", ctrlKey: true });
  t.fireEvent.keyDown(field(t), { key: "Enter", isComposing: true });
  assert.deepEqual(sent, []);
  t.fireEvent.keyDown(field(t), { key: "Enter" });
  assert.deepEqual(sent, ["Hello"]);
  assert.equal(field(t).value, "");
});

test("an empty or blank field sends nothing and puts the person back in the field", async () => {
  const sent = [];
  const t = await show({ onSend: (text) => sent.push(text) });
  const send = t.screen.getByRole("button", { name: "Send" });
  send.focus();
  t.fireEvent.click(send);
  assert.equal(document.activeElement, field(t));
  t.fireEvent.change(field(t), { target: { value: "    " } });
  t.fireEvent.keyDown(field(t), { key: "Enter" });
  t.fireEvent.click(send);
  assert.deepEqual(sent, []);
});

test("while the agent has not answered Send shows its ring, a quiet Thinking line shows, and nothing is sent", async () => {
  const sent = [];
  const vm = fromFixture("AgentChat");
  vm.pending = true;
  const t = await show({ vm, onSend: (text) => sent.push(text) });
  assert.equal(t.screen.getByRole("status").textContent, "Thinking");
  const send = t.screen.getByRole("button", { name: "Send" });
  assert.equal(send.getAttribute("aria-busy"), "true");
  t.fireEvent.change(field(t), { target: { value: "Another one" } });
  t.fireEvent.click(send);
  t.fireEvent.keyDown(field(t), { key: "Enter" });
  assert.deepEqual(sent, []);
  // The typed words stay for when the answer comes.
  assert.equal(field(t).value, "Another one");
  const done = fromFixture("AgentChat");
  t.rerender({ vm: done });
  assert.equal(t.screen.queryByText("Thinking"), null);
  assert.notEqual(
    t.screen.getByRole("button", { name: "Send" }).getAttribute("aria-busy"),
    "true",
  );
});

test("a refused send puts the words back, says so, and can be sent again", async () => {
  let calls = 0;
  const t = await show({
    onSend: async () => {
      calls += 1;
      if (calls === 1) throw new Error("offline");
    },
  });
  t.fireEvent.change(field(t), { target: { value: "Try this" } });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Send" }));
  const alert = await t.screen.findByRole("alert");
  assert.equal(alert.textContent, "That did not go through. Try again.");
  assert.equal(field(t).value, "Try this");
  t.fireEvent.click(t.screen.getByRole("button", { name: "Send" }));
  await flush();
  assert.equal(calls, 2);
  assert.equal(t.screen.queryByRole("alert"), null);
});

test("a second send while the first is on its way sends nothing more", async () => {
  let calls = 0;
  let release;
  const t = await show({
    onSend: () => {
      calls += 1;
      return new Promise((resolve) => {
        release = resolve;
      });
    },
  });
  t.fireEvent.change(field(t), { target: { value: "One" } });
  t.fireEvent.keyDown(field(t), { key: "Enter" });
  t.fireEvent.change(field(t), { target: { value: "Two" } });
  t.fireEvent.keyDown(field(t), { key: "Enter" });
  assert.equal(calls, 1);
  release();
  await flush();
});

test("the scope chip shows only when a scope is given", async () => {
  const t = await show();
  assert.equal(t.screen.queryByText("3 prospects selected"), null);
  const vm = fromFixture("AgentChat");
  vm.scope = { label: "3 prospects selected" };
  t.rerender({ vm });
  assert.ok(t.screen.getByText("3 prospects selected"));
});

test("the panel stands alone: no frame, the same thread, sending and answers", async () => {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { TalkPanel } = await import("./TalkPanel.tsx");
  const log = [];
  const vm = fromFixture("AgentChat");
  rtl.render(
    createElement(TalkPanel, {
      vm,
      onSend: (text) => log.push(`send:${text}`),
      onQuickAnswer: (a) => log.push(`answer:${a}`),
    }),
  );
  assert.equal(rtl.screen.queryByRole("navigation"), null);
  assert.equal(rtl.screen.queryByRole("heading"), null);
  assert.ok(
    rtl.screen.getByRole("log", { name: "Conversation with Designer" }),
  );
  rtl.fireEvent.click(
    rtl.screen.getByRole("button", { name: "Only this time" }),
  );
  await flush();
  rtl.fireEvent.change(rtl.screen.getByRole("textbox", { name: "Message" }), {
    target: { value: "Hi" },
  });
  rtl.fireEvent.click(rtl.screen.getByRole("button", { name: "Send" }));
  assert.deepEqual(log, ["answer:Only this time", "send:Hi"]);
});

test("the header: On, Pause and the other tabs report; Talk is this page", async () => {
  const log = [];
  const t = await show({
    onToggleOn: (on) => log.push(`on:${on}`),
    onPause: () => log.push("pause"),
    onTab: (tab) => log.push(`tab:${tab}`),
  });
  t.fireEvent.click(t.screen.getByRole("switch", { name: "On" }));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Pause" }));
  t.fireEvent.click(t.screen.getByRole("link", { name: "Work" }));
  t.fireEvent.click(t.screen.getByRole("link", { name: "Talk to Designer" }));
  t.fireEvent.click(t.screen.getByRole("link", { name: "Talk" }));
  assert.deepEqual(log, ["on:false", "pause", "tab:work"]);
});
