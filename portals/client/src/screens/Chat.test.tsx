// Talk to us behaviour (client/CallBack, client/CallDone, client/ChatPerson): a quick question calls onQuick and never
// fills the input, sending trims and ignores empty text, the thread is announced once (only the newest message sits in
// the live region), and the hand-off card and the person header follow the view model. The pixels and the exact copy
// are checked by `pnpm -C portals/client test:screens`; this file checks what a picture cannot.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { JSDOM } from "jsdom";
import type { CallBackVm } from "./CallBack.vm.ts";
import type { CallDoneVm } from "./CallDone.vm.ts";
import type { ChatPersonVm } from "./ChatPerson.vm.ts";

const fixtureDir = path.resolve(
  import.meta.dirname,
  "../../../../ui-refs/fixtures/client",
);
const read = <T,>(name: string): T =>
  JSON.parse(readFileSync(path.join(fixtureDir, `${name}.json`), "utf8"));
const callBack = read<CallBackVm>("CallBack");
const callDone = read<CallDoneVm>("CallDone");
const chatPerson = read<ChatPersonVm>("ChatPerson");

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

async function tools() {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const screens = {
    CallBack: (await import("./CallBack.tsx")).CallBackScreen,
    CallDone: (await import("./CallDone.tsx")).CallDoneScreen,
    ChatPerson: (await import("./ChatPerson.tsx")).ChatPersonScreen,
  };
  return { createElement, ...rtl, screens };
}

test("tapping a quick question calls onQuick with its key and does not fill the input", async () => {
  const { createElement, render, within, fireEvent, screens } = await tools();
  const asked: string[] = [];
  render(
    createElement(screens.CallBack, {
      vm: callBack,
      onQuick: (key: string) => asked.push(key),
    }),
  );
  const body = within(document.body);
  fireEvent.click(body.getByRole("button", { name: "How do I pay?" }));
  fireEvent.click(body.getByRole("button", { name: "I need a person" }));
  assert.deepEqual(asked, ["pay", "person"]);
  assert.equal(
    (body.getByLabelText("Your message") as HTMLInputElement).value,
    "",
  );
});

test("the chips are the questions in vm.quick, in order, and follow a new view model", async () => {
  const { createElement, render, within, screens } = await tools();
  const view = render(createElement(screens.CallBack, { vm: callBack }));
  const body = within(document.body);
  const chips = () =>
    body
      .getAllByRole("button")
      .map((b) => b.textContent)
      .filter((text) => text !== "" && text !== null);
  assert.deepEqual(chips(), [
    "How do I pay?",
    "Can I cancel?",
    "I need a person",
  ]);
  view.rerender(
    createElement(screens.CallBack, {
      vm: { ...callBack, quick: ["photos", "cancel"] },
    }),
  );
  assert.deepEqual(chips(), [
    "Can I change the photos on the website?",
    "Can I cancel?",
  ]);
  view.rerender(
    createElement(screens.CallBack, { vm: { ...callBack, quick: [] } }),
  );
  assert.deepEqual(chips(), []);
});

test("sending trims the text, ignores empty text and clears the input", async () => {
  const { createElement, render, within, fireEvent, screens } = await tools();
  const sent: string[] = [];
  render(
    createElement(screens.CallBack, {
      vm: callBack,
      onSend: (text: string) => sent.push(text),
    }),
  );
  const body = within(document.body);
  const input = body.getByLabelText("Your message") as HTMLInputElement;
  const send = body.getByRole("button", { name: "Send" });

  fireEvent.click(send);
  fireEvent.change(input, { target: { value: "   " } });
  fireEvent.click(send);
  fireEvent.keyDown(input, { key: "Enter" });
  assert.deepEqual(sent, [], "empty and blank text is never sent");

  fireEvent.change(input, { target: { value: "  Can I pay by card?  " } });
  fireEvent.click(send);
  assert.deepEqual(sent, ["Can I pay by card?"]);
  assert.equal(input.value, "", "the input is cleared after a send");

  fireEvent.change(input, { target: { value: "And on the 1st?\n" } });
  fireEvent.keyDown(input, { key: "Enter" });
  assert.deepEqual(
    sent,
    ["Can I pay by card?", "And on the 1st?"],
    "Enter sends too",
  );
});

test("the thread is a named log, and the live region holds only the newest message when one arrives", async () => {
  const { createElement, render, within, screens } = await tools();
  const view = render(createElement(screens.CallBack, { vm: callBack }));
  const body = within(document.body);
  assert.ok(body.getByRole("log", { name: "Messages" }));
  const status = document.querySelector('[role="status"][aria-live="polite"]');
  assert.ok(
    status,
    "a polite live region exists from the first draw, so a later change is announced",
  );
  assert.equal(
    status.textContent,
    callBack.messages[2]?.text,
    "the newest message from someone else",
  );

  const arrived = {
    id: "m4",
    from: "agent" as const,
    text: "Cancel any time, no fee.",
  };
  view.rerender(
    createElement(screens.CallBack, {
      vm: { ...callBack, messages: [...callBack.messages, arrived] },
    }),
  );
  assert.equal(
    status.textContent,
    "Cancel any time, no fee.",
    "only the new message, not the history",
  );
  assert.equal(
    body.getByRole("log", { name: "Messages" }).getAttribute("aria-live"),
    "off",
    "the log itself is not read out again",
  );
  assert.ok(
    body.getByText("Cancel any time, no fee.", { selector: "[role=log] *" }),
    "and it is in the thread",
  );

  const mine = { id: "m5", from: "me" as const, text: "Thanks" };
  view.rerender(
    createElement(screens.CallBack, {
      vm: { ...callBack, messages: [...callBack.messages, arrived, mine] },
    }),
  );
  assert.equal(
    status.textContent,
    "",
    "the owner's own message is not announced to the owner",
  );
});

test("the hand-off card shows only when the chat is handed off, and names her from the view model", async () => {
  const { createElement, render, within, screens } = await tools();
  const first = render(createElement(screens.CallBack, { vm: callBack }));
  assert.equal(
    within(document.body).queryByText(/will answer here today/),
    null,
    "not for the assistant state",
  );
  first.unmount();

  const second = render(createElement(screens.CallDone, { vm: callDone }));
  const body = within(document.body);
  assert.ok(body.getByText("Lerato will answer here today"));
  assert.ok(
    body.getByText(
      "We tell you on WhatsApp when she does. She has this chat, so you don't repeat yourself.",
    ),
  );
  second.rerender(
    createElement(screens.CallDone, {
      vm: { ...callDone, handedOff: { firstName: "Edmund" } },
    }),
  );
  assert.ok(body.getByText("Edmund will answer here today"));
  assert.equal(body.queryByText("Lerato will answer here today"), null);
  assert.equal(body.queryByText("LK"), null);
});

test("the person header shows only when a person has the chat, and the assistant header is not drawn", async () => {
  const { createElement, render, within, screens } = await tools();
  const first = render(createElement(screens.CallBack, { vm: callBack }));
  assert.ok(within(document.body).getByText("Signal Story assistant"));
  assert.equal(
    within(document.body).queryByText("A person. Answers on weekdays."),
    null,
  );
  first.unmount();

  const second = render(createElement(screens.ChatPerson, { vm: chatPerson }));
  const body = within(document.body);
  assert.ok(body.getByText("Lerato from Signal Story"));
  assert.ok(body.getByText("A person. Answers on weekdays."));
  assert.ok(body.getByText("LK"));
  assert.equal(body.queryByText("Signal Story assistant"), null);
  assert.equal(
    body.queryByText(/will answer here today/),
    null,
    "no hand-off card once a person has the chat",
  );
  second.rerender(
    createElement(screens.ChatPerson, {
      vm: { ...chatPerson, person: { initials: "ED", firstName: "Edmund" } },
    }),
  );
  assert.ok(body.getByText("Edmund from Signal Story"));
  assert.ok(body.getByText("ED"));
});

test("Call me instead calls onCallMe, and the links go where the view model says", async () => {
  const { createElement, render, within, fireEvent, screens } = await tools();
  let calls = 0;
  const first = render(
    createElement(screens.CallDone, {
      vm: callDone,
      onCallMe: () => (calls += 1),
    }),
  );
  let body = within(document.body);
  fireEvent.click(body.getByRole("button", { name: "Call me instead" }));
  assert.equal(calls, 1);
  assert.equal(
    body.getByRole("link", { name: "Back to my website" }).getAttribute("href"),
    "/preview",
  );
  assert.equal(
    body.getByRole("link", { name: "Back" }).getAttribute("href"),
    "/preview",
  );
  first.unmount();

  render(
    createElement(screens.ChatPerson, {
      vm: chatPerson,
      onCallMe: () => (calls += 1),
    }),
  );
  body = within(document.body);
  fireEvent.click(body.getByRole("button", { name: "Call me instead" }));
  assert.equal(calls, 2);
  assert.equal(
    body.getByRole("link", { name: "Ok, let me start" }).getAttribute("href"),
    "/plans",
  );
});

test("without a start link the person chat has no Ok, let me start button", async () => {
  const { createElement, render, within, screens } = await tools();
  const { startHref: _removed, ...rest } = chatPerson;
  render(createElement(screens.ChatPerson, { vm: rest }));
  assert.equal(within(document.body).queryByText("Ok, let me start"), null);
});

test("the owner's words are shown as text, never as markup", async () => {
  const { createElement, render, within, screens } = await tools();
  const vm: CallBackVm = {
    ...callBack,
    messages: [{ id: "x", from: "me", text: "<b>Hi</b> & <img src=x>" }],
  };
  render(createElement(screens.CallBack, { vm }));
  assert.ok(
    within(document.body).getAllByText("<b>Hi</b> & <img src=x>").length >= 1,
  );
  assert.equal(document.querySelector("img"), null);
});
