// Needs screen: tabs and filters call onQuery, a row opens its detail, a reply or Done takes the row out of the list at once
// and puts it back (with the draft and a notice) when refused, and Give to an entrepreneur, Call and Open the lead each reach
// their handler. Each of these fails if its wiring is removed (renderToStaticMarkup never clicks).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixture = JSON.parse(
  readFileSync(
    path.resolve(here, "../../../../ui-refs/fixtures/admin/Needs.json"),
    "utf8",
  ),
);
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

async function show(props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { NeedsScreen } = await import("./Needs.tsx");
  const view = (extra) =>
    createElement(NeedsScreen, { vm: fixture, ...props, ...extra });
  const { container, rerender } = rtl.render(view());
  return { ...rtl, container, again: (extra) => rerender(view(extra)) };
}

const KASI = "need-kasi-coals";
const ZODWA = "need-zodwa-hair-studio";
const replyBox = (screen) => screen.getByLabelText("Reply as Signal Story");
const sendReply = (screen) =>
  screen.getByRole("button", { name: "Send reply" });
const doneButton = (screen) => screen.getByRole("button", { name: "Done" });
const give = (screen) =>
  screen.getByRole("button", { name: "Give to an entrepreneur" });
const row = (screen, name) => screen.queryByRole("link", { name });
const isDisabled = (el) => el.getAttribute("aria-disabled") === "true";

/** A view model with the detail of another row open (what the server sends after `onSelect`). */
function open(id, name) {
  return {
    ...fixture,
    selectedId: id,
    detail: {
      ...fixture.detail,
      id,
      leadId: `lead-${id}`,
      name,
      transcript: [{ from: "owner", name: "Zodwa", text: "Hello" }],
    },
  };
}

function later() {
  let settle = {};
  const promise = new Promise((resolve, reject) => {
    settle = { resolve, reject };
  });
  return { promise, ...settle };
}

test("the tabs and filters carry the server's counts, queries included", async () => {
  const t = await show({
    vm: {
      ...fixture,
      tabs: fixture.tabs.map((x) =>
        x.tab === "queries" ? { ...x, count: 0 } : x,
      ),
    },
  });
  const chip = (name) => t.screen.getByRole("button", { name });
  assert.ok(chip("All5"));
  assert.ok(chip("Chats2"));
  assert.ok(chip("Domains1"));
  assert.ok(chip("Previews1"));
  assert.ok(chip("Queries0"));
  assert.ok(chip("Everyone5"));
  assert.ok(chip("Signal Story4"));
  assert.ok(chip("Entrepreneurs1"));
  assert.equal(chip("All5").getAttribute("aria-pressed"), "true");
  assert.equal(chip("Everyone5").getAttribute("aria-pressed"), "true");
});

test("a tab calls onQuery with the tab and the filter on now, and shows at once", async () => {
  const queries = [];
  const t = await show({ onQuery: (q) => queries.push(q) });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Chats2" }));
  assert.deepEqual(queries, [{ tab: "chats", who: "everyone" }]);
  assert.equal(
    t.screen
      .getByRole("button", { name: "Chats2" })
      .getAttribute("aria-pressed"),
    "true",
  );
  assert.equal(
    t.screen.getByRole("button", { name: "All5" }).getAttribute("aria-pressed"),
    "false",
  );
});

test("a filter calls onQuery with the filter and the tab on now", async () => {
  const queries = [];
  const t = await show({ onQuery: (q) => queries.push(q) });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Domains1" }));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Entrepreneurs1" }));
  assert.deepEqual(queries, [
    { tab: "domains", who: "everyone" },
    { tab: "domains", who: "entrepreneurs" },
  ]);
});

test("pressing the tab or filter that is already on asks nothing", async () => {
  const queries = [];
  const t = await show({ onQuery: (q) => queries.push(q) });
  t.fireEvent.click(t.screen.getByRole("button", { name: "All5" }));
  t.fireEvent.click(t.screen.getByRole("button", { name: "Everyone5" }));
  assert.deepEqual(queries, []);
});

test("the view model's tab wins when the server answers with another one", async () => {
  const t = await show();
  t.again({ vm: { ...fixture, tab: "previews" } });
  assert.equal(
    t.screen
      .getByRole("button", { name: "Previews1" })
      .getAttribute("aria-pressed"),
    "true",
  );
});

test("each row says what it is with its own words and who has it", async () => {
  const t = await show();
  for (const label of [
    "Chat handed over",
    "Preview held back",
    "Commission query",
    "Wants to talk",
    "Domain stuck",
  ]) {
    assert.ok(t.screen.getAllByText(label).length > 0, label);
  }
  assert.ok(t.screen.getByText("With Thabo M."));
  assert.equal(t.screen.getAllByText("With Signal Story").length, 4);
});

test("opening a row calls onSelect with its id and marks it open; Cmd-click is left to the browser", async () => {
  const opened = [];
  const t = await show({ onSelect: (id) => opened.push(id) });
  t.fireEvent.click(row(t.screen, /Zodwa Hair Studio/), { metaKey: true });
  assert.deepEqual(opened, []);
  const followed = t.fireEvent.click(row(t.screen, /Zodwa Hair Studio/));
  assert.deepEqual(opened, [ZODWA]);
  assert.equal(followed, false, "the click is handled, not followed");
  assert.equal(
    row(t.screen, /Zodwa Hair Studio/).getAttribute("aria-current"),
    "true",
  );
  assert.equal(row(t.screen, /Kasi Coals/).getAttribute("aria-current"), null);
});

test("the open item shows only when its detail has arrived for that row", async () => {
  const t = await show();
  assert.ok(t.screen.getByRole("heading", { name: "Kasi Coals" }));
  t.fireEvent.click(row(t.screen, /Zodwa Hair Studio/));
  assert.equal(
    t.screen.queryByLabelText("Reply as Signal Story"),
    null,
    "no panel for a row whose detail has not come",
  );
  t.again({ vm: open(ZODWA, "Zodwa Hair Studio") });
  assert.ok(t.screen.getByRole("heading", { name: "Zodwa Hair Studio" }));
});

test("the open item goes when its row is no longer in the list", async () => {
  const t = await show();
  t.again({ vm: { ...fixture, rows: fixture.rows.slice(1) } });
  assert.equal(t.screen.queryByLabelText("Reply as Signal Story"), null);
});

test("Send reply sends the trimmed text for the open row, and the row leaves the list at once", async () => {
  const sent = later();
  const calls = [];
  const t = await show({
    onReply: (id, text) => {
      calls.push([id, text]);
      return sent.promise;
    },
  });
  t.fireEvent.change(replyBox(t.screen), {
    target: { value: "  We can do R450.  " },
  });
  t.fireEvent.click(sendReply(t.screen));
  assert.deepEqual(calls, [[KASI, "We can do R450."]]);
  assert.equal(
    row(t.screen, /Kasi Coals/),
    null,
    "gone before the server answers",
  );
  assert.ok(row(t.screen, /Zodwa Hair Studio/));
  await t.act(async () => sent.resolve());
  assert.equal(row(t.screen, /Kasi Coals/), null, "and gone once it did");
});

test("an empty or blank reply sends nothing and the row stays", async () => {
  const calls = [];
  const t = await show({ onReply: (id, text) => calls.push([id, text]) });
  t.fireEvent.click(sendReply(t.screen));
  t.fireEvent.change(replyBox(t.screen), { target: { value: "   " } });
  t.fireEvent.click(sendReply(t.screen));
  assert.deepEqual(calls, []);
  assert.ok(row(t.screen, /Kasi Coals/));
});

test("a refused reply brings the row back with the draft in the box and a notice", async () => {
  const errors = console.error;
  console.error = () => {};
  try {
    const sent = later();
    const t = await show({ onReply: () => sent.promise });
    t.fireEvent.change(replyBox(t.screen), { target: { value: "Try this" } });
    t.fireEvent.click(sendReply(t.screen));
    assert.equal(row(t.screen, /Kasi Coals/), null);
    await t.act(async () => sent.reject(new Error("no")));
    assert.ok(row(t.screen, /Kasi Coals/), "the row is back");
    assert.equal(replyBox(t.screen).value, "Try this", "the draft is kept");
    assert.equal(
      (await t.screen.findByRole("alert")).textContent,
      "That did not go. Try again.",
    );
    // And it can be sent again.
    t.fireEvent.click(sendReply(t.screen));
    assert.equal(row(t.screen, /Kasi Coals/), null);
    await t.act(async () => {});
  } finally {
    console.error = errors;
  }
});

test("a sent reply's draft is gone, and a new list from the server shows the rows it holds", async () => {
  const t = await show({ onReply: () => Promise.resolve() });
  t.fireEvent.change(replyBox(t.screen), { target: { value: "Done it" } });
  t.fireEvent.click(sendReply(t.screen));
  await t.act(async () => {});
  assert.equal(row(t.screen, /Kasi Coals/), null);
  // The server's list still holds the chat (a new list, new rows): it is the truth, so it shows.
  t.again({
    vm: { ...fixture, rows: [...fixture.rows].reverse() },
  });
  assert.ok(row(t.screen, /Kasi Coals/));
  assert.equal(
    replyBox(t.screen).value,
    "",
    "the sent draft did not come back",
  );
});

test("a reply is kept per row while another row is open", async () => {
  const t = await show();
  t.fireEvent.change(replyBox(t.screen), { target: { value: "For Kasi" } });
  t.again({ vm: open(ZODWA, "Zodwa Hair Studio") });
  t.fireEvent.click(row(t.screen, /Zodwa Hair Studio/));
  assert.equal(replyBox(t.screen).value, "");
  t.again({ vm: fixture });
  t.fireEvent.click(row(t.screen, /Kasi Coals/));
  assert.equal(replyBox(t.screen).value, "For Kasi");
});

test("Done calls onDone with the row's id and the row leaves; a refusal brings it back", async () => {
  const errors = console.error;
  console.error = () => {};
  try {
    const finished = later();
    const calls = [];
    const t = await show({
      onDone: (id) => {
        calls.push(id);
        return finished.promise;
      },
    });
    t.fireEvent.click(doneButton(t.screen));
    assert.deepEqual(calls, [KASI]);
    assert.equal(row(t.screen, /Kasi Coals/), null);
    await t.act(async () => finished.reject(new Error("no")));
    assert.ok(row(t.screen, /Kasi Coals/));
    assert.equal(
      (await t.screen.findByRole("alert")).textContent,
      "That did not go. Try again.",
    );
  } finally {
    console.error = errors;
  }
});

test("without a handler, Send reply and Done do not take the row out of the list", async () => {
  const t = await show();
  t.fireEvent.change(replyBox(t.screen), { target: { value: "Hello" } });
  t.fireEvent.click(sendReply(t.screen));
  t.fireEvent.click(doneButton(t.screen));
  assert.ok(row(t.screen, /Kasi Coals/));
});

test("Give to an entrepreneur is disabled while the view model says it cannot be", async () => {
  const calls = [];
  const t = await show({
    vm: { ...fixture, canGiveToEntrepreneur: false },
    onGiveToEntrepreneur: (id) => calls.push(id),
  });
  assert.equal(isDisabled(give(t.screen)), true);
  t.fireEvent.click(give(t.screen));
  assert.deepEqual(calls, []);
});

test("Give to an entrepreneur calls its handler with the row's id when it can be", async () => {
  const calls = [];
  const t = await show({ onGiveToEntrepreneur: (id) => calls.push(id) });
  assert.equal(isDisabled(give(t.screen)), false);
  t.fireEvent.click(give(t.screen));
  assert.deepEqual(calls, [KASI]);
  assert.ok(
    row(t.screen, /Kasi Coals/),
    "the row stays: it only changes hands",
  );
});

test("Call reaches onCallInstead and Open the lead reaches onOpenLead with the lead's id", async () => {
  const calls = [];
  const t = await show({
    onCallInstead: (id) => calls.push(["call", id]),
    onOpenLead: (id) => calls.push(["lead", id]),
  });
  const call = t.screen.getByRole("link", { name: "Call 082 555 0142" });
  const lead = t.screen.getByRole("link", { name: "Open the lead" });
  assert.equal(t.fireEvent.click(call), false);
  assert.equal(t.fireEvent.click(lead), false);
  assert.deepEqual(calls, [
    ["call", KASI],
    ["lead", "lead-kasi-coals"],
  ]);
  t.fireEvent.click(call, { metaKey: true });
  t.fireEvent.click(lead, { ctrlKey: true });
  assert.equal(calls.length, 2, "a Cmd or Ctrl click is the browser's");
});

test("with nothing wired, Call and Open the lead are plain links", async () => {
  const t = await show();
  const call = t.screen.getByRole("link", { name: "Call 082 555 0142" });
  assert.equal(call.getAttribute("href"), "tel:0825550142");
  assert.equal(t.fireEvent.click(call), true);
});

test("the chat shows who said what", async () => {
  const t = await show();
  const log = t.screen.getByRole("log", { name: "The chat so far" });
  assert.match(log.textContent, /Thabo.*Can I change the photos/);
  assert.match(log.textContent, /Assistant.*Any photo can change/);
});

test("Send reply announces as disabled while the box is empty or blank, and not once there is text", async () => {
  const t = await show({ onReply: () => {} });
  assert.equal(sendReply(t.screen).getAttribute("aria-disabled"), "true");
  t.fireEvent.change(replyBox(t.screen), { target: { value: "   " } });
  assert.equal(sendReply(t.screen).getAttribute("aria-disabled"), "true");
  t.fireEvent.change(replyBox(t.screen), { target: { value: "Hello" } });
  assert.equal(sendReply(t.screen).getAttribute("aria-disabled"), null);
  t.fireEvent.change(replyBox(t.screen), { target: { value: "" } });
  assert.equal(sendReply(t.screen).getAttribute("aria-disabled"), "true");
});

test("Send reply keeps the board's ready look while it announces as disabled", async () => {
  const t = await show({ onReply: () => {} });
  const button = sendReply(t.screen);
  assert.equal(button.getAttribute("data-soft-disabled"), "true");
  assert.equal(button.getAttribute("data-variant"), "primary");
});

test("an empty or blank press never calls onReply", async () => {
  const calls = [];
  const t = await show({ onReply: (id, text) => calls.push([id, text]) });
  t.fireEvent.click(sendReply(t.screen));
  t.fireEvent.change(replyBox(t.screen), { target: { value: " \n " } });
  t.fireEvent.click(sendReply(t.screen));
  assert.deepEqual(calls, []);
  assert.ok(row(t.screen, /Kasi Coals/));
});

test("Enter in the reply box never sends: only the Send reply button does, and the text keeps its newline", async () => {
  const calls = [];
  const t = await show({ onReply: (id, text) => calls.push([id, text]) });
  const box = replyBox(t.screen);
  t.fireEvent.change(box, { target: { value: "Yes, R450\nCall me" } });
  t.fireEvent.keyDown(box, { key: "Enter" });
  t.fireEvent.keyDown(box, { key: "Enter", shiftKey: true });
  t.fireEvent.keyDown(box, { key: "Enter", ctrlKey: true });
  t.fireEvent.keyDown(box, { key: "Enter", metaKey: true });
  assert.deepEqual(calls, []);
  assert.equal(replyBox(t.screen).value, "Yes, R450\nCall me");
  t.fireEvent.click(sendReply(t.screen));
  assert.deepEqual(calls, [[KASI, "Yes, R450\nCall me"]]);
});

test("an empty list says so and keeps the tabs", async () => {
  const t = await show({
    vm: { ...fixture, rows: [], selectedId: null, detail: null },
  });
  assert.ok(
    t.screen.getByRole("heading", {
      name: "Nothing needs a person right now.",
    }),
  );
  assert.ok(t.screen.getByRole("button", { name: "All5" }));
});
