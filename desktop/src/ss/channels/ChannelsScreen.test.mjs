// P6-T03: the Channels screen. The look is checked by the board pixel check (pnpm -C desktop test:screens --grep Channels);
// this is what the VM promises and what a person does: pick a channel, send a line, approve once.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";
import { channelsNeedingYou, formatFeedTime } from "./ChannelsScreen.vm.ts";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});
const fixture = JSON.parse(
  readFileSync(
    fileURLToPath(
      new URL(
        "../../../../ui-refs/fixtures/admin/Channels.json",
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
  const { ChannelsScreen } = await import("./ChannelsScreen.tsx");
  const view = rtl.render(createElement(ChannelsScreen, props));
  const rerender = (next) => view.rerender(createElement(ChannelsScreen, next));
  return { ...rtl, rerender };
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

test("channel list order and counts as drawn", () => {
  const vm = fromFixture();
  assert.deepEqual(
    vm.channels.map((c) => c.slug),
    [
      "today",
      "outreach",
      "previews",
      "going-live",
      "posts",
      "money",
      "entrepreneurs",
    ],
  );
  assert.deepEqual(channelsNeedingYou(vm), [
    ["today", 2],
    ["previews", 3],
    ["going-live", 1],
  ]);
  assert.equal(vm.waitingCount, 4);
});

test("times show in Africa/Johannesburg", () => {
  assert.equal(formatFeedTime("2026-12-09T06:20:00Z"), "08:20");
  assert.equal(formatFeedTime("2026-12-09T22:05:00Z"), "00:05");
  assert.equal(formatFeedTime("not a time"), "");
});

test("the sidebar draws the rows from the VM and marks the open channel as the current page", async () => {
  const t = await show({ vm: fromFixture() });
  const sidebar = t.screen.getByRole("navigation", { name: "Channels" });
  const links = [...sidebar.querySelectorAll("a")].map(
    (a) => a.getAttribute("aria-label") ?? a.textContent,
  );
  assert.deepEqual(links.slice(0, 8), [
    "Threads waiting for you, 4",
    "today, 2",
    "#outreach",
    "previews, 3",
    "going-live, 1",
    "#posts",
    "#money",
    "#entrepreneurs",
  ]);
  const current = sidebar.querySelectorAll('[aria-current="page"]');
  assert.equal(current.length, 1);
  assert.match(current[0].textContent, /previews/);
  // The page follows the VM: a different channel is current once the VM says so.
  t.rerender({
    vm: { ...fromFixture(), activeSlug: "money", open: undefined },
  });
  const after = t.screen
    .getByRole("navigation", { name: "Channels" })
    .querySelectorAll('[aria-current="page"]');
  assert.equal(after.length, 1);
  assert.match(after[0].textContent, /money/);
});

test("the feed shows each item with its state chip, replies link and time in Johannesburg", async () => {
  const t = await show({ vm: fromFixture() });
  const feed = t.screen.getByRole("log", { name: "#previews" });
  const rows = feed.querySelectorAll("article");
  assert.equal(rows.length, 4);
  assert.deepEqual(
    [...rows].map((r) => r.querySelector("time").textContent),
    ["08:20", "08:45", "09:01", "09:38"],
  );
  assert.deepEqual(
    [...rows].map((r) => r.getAttribute("data-needs-you")),
    [null, null, "true", null],
  );
  const links = [...feed.querySelectorAll("a")].map((a) => a.textContent);
  assert.deepEqual(links, ["2 replies", "1 reply", "4 replies"]);
  assert.match(rows[0].textContent, /@Designer can you change them\?/);
  assert.match(rows[3].textContent, /Sent to the owner at 09:40/);
});

test("approve locks while sending: one click, the button is busy, onApprove is called once", async () => {
  const pending = deferred();
  const calls = [];
  const t = await show({
    vm: fromFixture(),
    onApprove: (id) => {
      calls.push(id);
      return pending.promise;
    },
  });
  const approve = () => t.screen.getByRole("button", { name: "Approve" });
  t.fireEvent.click(approve());
  t.fireEvent.click(approve());
  t.fireEvent.click(approve());
  assert.deepEqual(calls, ["ask-zodwa-send"]);
  assert.equal(approve().getAttribute("aria-busy"), "true");
  assert.equal(approve().getAttribute("aria-disabled"), null);
});

test("approve unlocks when the promise settles, so a failed send can be tried again", async () => {
  const first = deferred();
  const calls = [];
  const t = await show({
    vm: fromFixture(),
    onApprove: (id) => {
      calls.push(id);
      return calls.length === 1 ? first.promise : new Promise(() => {});
    },
  });
  const approve = () => t.screen.getByRole("button", { name: "Approve" });
  t.fireEvent.click(approve());
  assert.equal(approve().getAttribute("aria-busy"), "true");
  await t.act(async () => {
    first.reject(new Error("offline"));
    await first.promise.catch(() => {});
  });
  assert.equal(approve().getAttribute("aria-busy"), null);
  t.fireEvent.click(approve());
  assert.equal(calls.length, 2);
});

test("approve with no promise stays locked until the question leaves the thread", async () => {
  const calls = [];
  const vm = fromFixture();
  const t = await show({ vm, onApprove: (id) => void calls.push(id) });
  const approve = () => t.screen.queryByRole("button", { name: "Approve" });
  t.fireEvent.click(approve());
  t.fireEvent.click(approve());
  assert.equal(calls.length, 1);
  // The parent answers: the question is gone, the button with it, and nothing stays locked for the next question.
  const done = fromFixture();
  done.open.messages[3].ask = undefined;
  t.rerender({ vm: done, onApprove: (id) => void calls.push(id) });
  assert.equal(approve(), null);
  const next = fromFixture();
  next.open.messages[3].ask = {
    id: "ask-next",
    question: "Send this one too?",
    lookHref: "#x",
  };
  t.rerender({ vm: next, onApprove: (id) => void calls.push(id) });
  t.fireEvent.click(approve());
  assert.deepEqual(calls, ["ask-zodwa-send", "ask-next"]);
});

test("Look first is a link to the preview, not an approval", async () => {
  const calls = [];
  const t = await show({
    vm: fromFixture(),
    onApprove: (id) => void calls.push(id),
  });
  const look = t.screen.getByRole("link", { name: "Look first" });
  assert.equal(look.getAttribute("href"), "#preview/zodwa-hair-studio");
  t.fireEvent.click(look);
  assert.deepEqual(calls, []);
});

test("the channel box sends the trimmed line on Send and on Enter, empties itself and never sends an empty line", async () => {
  const sent = [];
  const t = await show({
    vm: fromFixture(),
    onSend: (text) => void sent.push(text),
  });
  const box = () => t.screen.getAllByLabelText("Message")[0];
  assert.equal(
    box().getAttribute("placeholder"),
    "Message #previews, or @ an agent",
  );
  const send = () => t.screen.getAllByRole("button", { name: "Send" })[0];
  t.fireEvent.change(box(), { target: { value: "  hello team  " } });
  t.fireEvent.click(send());
  assert.deepEqual(sent, ["hello team"]);
  assert.equal(box().value, "");
  t.fireEvent.click(send());
  t.fireEvent.change(box(), { target: { value: "   " } });
  t.fireEvent.submit(box().closest("form"));
  assert.deepEqual(sent, ["hello team"]);
  t.fireEvent.change(box(), { target: { value: "second" } });
  t.fireEvent.submit(box().closest("form"));
  assert.deepEqual(sent, ["hello team", "second"]);
});

test("the thread box replies in the thread, not in the channel", async () => {
  const sent = [];
  const replies = [];
  const t = await show({
    vm: fromFixture(),
    onSend: (text) => void sent.push(text),
    onReply: (text) => void replies.push(text),
  });
  const box = t.screen.getAllByLabelText("Message")[1];
  assert.equal(box.getAttribute("placeholder"), "Reply in this thread");
  t.fireEvent.change(box, { target: { value: "Yes please" } });
  t.fireEvent.submit(box.closest("form"));
  assert.deepEqual(replies, ["Yes please"]);
  assert.deepEqual(sent, []);
});

test("with no open thread the thread column is not drawn", async () => {
  const vm = fromFixture();
  vm.open = undefined;
  const t = await show({ vm });
  assert.equal(t.screen.queryByRole("complementary", { name: "Thread" }), null);
  assert.equal(t.screen.getAllByLabelText("Message").length, 1);
});
