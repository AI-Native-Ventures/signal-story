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
  const send = () => screen.getByRole("button", { name: "Send" });
  assert.equal(send().getAttribute("aria-disabled"), "true", "empty");
  fireEvent.click(send());
  fireEvent.change(screen.getByLabelText("Message"), {
    target: { value: "   " },
  });
  assert.equal(send().getAttribute("aria-disabled"), "true", "blank");
  fireEvent.click(send());
  fireEvent.submit(screen.getByLabelText("Message").closest("form"));
  assert.deepEqual(sent, []);
  fireEvent.change(screen.getByLabelText("Message"), {
    target: { value: "Hello" },
  });
  assert.equal(send().getAttribute("aria-disabled"), null, "with text");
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
  await screen.findByDisplayValue("");
  assert.equal(box.value, "");
});

// The parent keeps one reply state per chat and hands the open chat its own (ThreadVm.reply).
const withReply = (reply, id = "corner-bakery", name = "Corner Bakery") => {
  const v = vm();
  v.thread.id = id;
  v.thread.name = name;
  v.thread.reply = reply;
  return v;
};
const sendDisabled = (screen) =>
  screen.getByRole("button", { name: "Send" }).getAttribute("aria-disabled");

test("reply: the box is read-only while a send is in flight, nothing typed then can be sent twice, accept empties it", async () => {
  const { screen, fireEvent, waitFor } = await tools();
  const sent = [];
  let accept;
  await draw({
    vm: vm(),
    onSend: (body, threadId) => {
      sent.push([body, threadId]);
      return new Promise((resolve) => {
        accept = resolve;
      });
    },
  });
  const box = screen.getByLabelText("Message");
  fireEvent.change(box, { target: { value: "First" } });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await waitFor(() => assert.equal(sent.length, 1));
  assert.equal(box.readOnly, true, "locked while on its way");
  assert.equal(sendDisabled(screen), "true");
  // Typing, a press and Enter during the send change nothing and send nothing.
  fireEvent.change(box, { target: { value: "First and more" } });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  fireEvent.submit(box.closest("form"));
  assert.equal(box.value, "First", "text typed during a send is not taken");
  accept();
  await waitFor(() => assert.equal(box.value, ""));
  await waitFor(() =>
    assert.equal(box.readOnly, false, "unlocked after accept"),
  );
  // Nothing is left in the box, so there is nothing to send a second time.
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  fireEvent.submit(box.closest("form"));
  assert.deepEqual(sent, [["First", "corner-bakery"]]);
});

test("reply refused: the box unlocks with the text intact, the server's message shows under it, and Send works again", async () => {
  const { screen, fireEvent, waitFor } = await tools();
  const sent = [];
  const refuse = (body) => {
    sent.push(body);
    return Promise.reject(new Error("409"));
  };
  const view = await draw({ vm: vm(), onSend: refuse });
  const box = screen.getByLabelText("Message");
  fireEvent.change(box, { target: { value: "A long reply" } });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await waitFor(() => assert.equal(sent.length, 1));
  await waitFor(() => assert.equal(box.readOnly, false));
  assert.equal(box.value, "A long reply");
  view.redraw({
    vm: withReply({
      state: "refused",
      message: "That number asked us to stop.",
    }),
    onSend: refuse,
  });
  assert.ok(screen.getByText("That number asked us to stop."));
  assert.equal(screen.getByLabelText("Message").value, "A long reply");
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await waitFor(() => assert.equal(sent.length, 2));
});

test("reply is per chat: a refusal for chat A never shows under chat B, and shows again back in A", async () => {
  const { act } = await tools();
  const { screen, fireEvent, waitFor } = await tools();
  const calls = [];
  let refuse;
  const onSend = (body, threadId) => {
    calls.push([body, threadId]);
    return new Promise((_, reject) => {
      refuse = reject;
    });
  };
  const A = (reply) => withReply(reply, "corner-bakery", "Corner Bakery");
  const B = (reply) => withReply(reply, "nomsa-beauty", "Nomsa Beauty");
  const open = { state: "open" };
  const view = await draw({ vm: A(open), onSend });
  fireEvent.change(screen.getByLabelText("Message"), {
    target: { value: "Reply for A" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  await waitFor(() => assert.equal(calls.length, 1));
  // The admin opens chat B while A's send is still on its way.
  view.redraw({ vm: B(open), onSend });
  assert.equal(screen.getByLabelText("Message").value, "", "B has its own box");
  assert.equal(
    screen.getByLabelText("Message").readOnly,
    false,
    "B is not locked",
  );
  // A's refusal lands. The parent keeps it for A, so B's own state is untouched.
  await act(async () => refuse(new Error("409")));
  assert.equal(screen.queryByText("Window closed for A.") === null, true);
  assert.equal(
    screen.getByLabelText("Message").getAttribute("aria-invalid"),
    null,
    "B shows no error",
  );
  // Back in A: its refusal is shown and its text is intact.
  view.redraw({
    vm: A({ state: "refused", message: "Window closed for A." }),
    onSend,
  });
  assert.ok(screen.getByText("Window closed for A."));
  assert.equal(screen.getByLabelText("Message").value, "Reply for A");
  assert.equal(screen.getByLabelText("Message").readOnly, false);
  // The send went out with A's id, not the open chat's.
  assert.deepEqual(calls, [["Reply for A", "corner-bakery"]]);
});

test("reply closed: outside the 24 hour window the box and Send are off and a notice says why", async () => {
  const { screen, fireEvent } = await tools();
  const sent = [];
  const view = await draw({ vm: vm(), onSend: (body) => sent.push(body) });
  assert.equal(
    screen.queryByText(/24 hour/) === null,
    true,
    "no notice when open",
  );
  view.redraw({
    vm: withReply({ state: "closed" }),
    onSend: (body) => sent.push(body),
  });
  const box = screen.getByLabelText("Message");
  assert.equal(box.disabled, true);
  assert.equal(sendDisabled(screen), "true");
  assert.match(
    screen.getByRole("status").textContent,
    /^Outside the 24 hour WhatsApp window\. You can reply when they write again\.$/,
  );
  fireEvent.change(box, { target: { value: "Hello" } });
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  fireEvent.submit(box.closest("form"));
  assert.deepEqual(sent, []);
});

test("composer: a draft stays with its chat, another chat starts with an empty box, and back in the first the draft is there", async () => {
  const { screen, fireEvent } = await tools();
  const view = await draw({ vm: vm() });
  fireEvent.change(screen.getByLabelText("Message"), {
    target: { value: "half a thought" },
  });
  view.redraw({ vm: withReply({ state: "open" }, "jozi-tiles", "Jozi Tiles") });
  assert.equal(screen.getByLabelText("Message").value, "");
  view.redraw({ vm: vm() });
  assert.equal(screen.getByLabelText("Message").value, "half a thought");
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
  assert.equal(
    container.textContent.includes(String.fromCharCode(0x2014)),
    false,
  );
});
