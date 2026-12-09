// Behaviour of the one-lead screen (P2-T06). The pixel and copy check against the board is
// `pnpm -C desktop test:screens --grep admin/Lead`; these tests cover what a picture cannot: the order of the timeline,
// the mark-as-lost confirm, the optional rows and the note.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixture = () =>
  JSON.parse(
    readFileSync(
      path.resolve(here, "../../../../ui-refs/fixtures/admin/Lead.json"),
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

async function mount(vm, props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { LeadScreen } = await import("./Lead.tsx");
  return {
    ...rtl,
    ...rtl.render(createElement(LeadScreen, { vm, ...props })),
  };
}

test("why_this_business: score, fit label, chips and facts", async () => {
  const { container, getByText, getByRole } = await mount(fixture());
  const card = getByRole("region", { name: "Why this business" });
  assert.ok(getByText("92"));
  assert.ok(getByText("Strong fit"));
  for (const chip of [
    "No website",
    "38 Google reviews",
    "On WhatsApp",
    "Furniture upholstery",
    "Facebook only",
  ])
    assert.ok(card.textContent.includes(chip), chip);
  assert.ok(card.textContent.includes("Online today"));
  assert.ok(card.textContent.includes("4.6 from 38 reviews"));
  const bar = container.querySelector('[role="progressbar"]');
  assert.equal(bar.getAttribute("aria-valuenow"), "92");
});

test("timeline_order: newest first, whatever order the data arrives in", async () => {
  const vm = fixture();
  vm.timeline = [...vm.timeline].reverse();
  const { getByRole } = await mount(vm);
  const list = getByRole("list", { name: "Conversation timeline" });
  assert.equal(list.querySelectorAll("li").length, 6);
  const labels = [...list.querySelectorAll("li > span:first-child")].map(
    (s) => s.textContent,
  );
  assert.deepEqual(labels, [
    "Today",
    "6 Dec",
    "3 Dec",
    "3 Dec",
    "3 Dec",
    "2 Dec",
  ]);
  const texts = [...list.querySelectorAll("li > span:last-child")].map(
    (s) => s.textContent,
  );
  assert.deepEqual(texts.slice(2, 5), [
    "Preview ready. Link sent on WhatsApp.",
    "Tapped Build it.",
    "First offer sent.",
  ]);
});

test("timeline_order: a day is read in Johannesburg time, not UTC", async () => {
  const vm = fixture();
  // 22:30 UTC on the 9th is 00:30 on the 10th in Johannesburg, and 21:30 UTC is 23:30 on the 9th there.
  vm.now = "2026-12-09T22:30:00Z";
  vm.timeline = [
    {
      at: "2026-12-09T22:00:00Z",
      text: "Just after midnight in Johannesburg.",
    },
    { at: "2026-12-09T21:30:00Z", text: "Half an hour before midnight there." },
  ];
  const { getByRole } = await mount(vm);
  const list = getByRole("list", { name: "Conversation timeline" });
  const labels = [...list.querySelectorAll("li > span:first-child")].map(
    (s) => s.textContent,
  );
  assert.deepEqual(labels, ["Today", "9 Dec"]);
});

test("mark_lost_confirms: opens a confirm with the vm's reasons and calls onMarkLost(reason) once", async () => {
  const calls = [];
  const { getByRole, queryByRole, within, fireEvent } = await mount(fixture(), {
    onMarkLost: (reason) => calls.push(reason),
  });
  assert.equal(queryByRole("dialog"), null);
  fireEvent.click(getByRole("button", { name: "Mark as lost" }));
  const dialog = getByRole("dialog");
  for (const reason of fixture().lostReasons)
    assert.ok(within(dialog).getByRole("button", { name: reason }), reason);
  const confirm = within(dialog).getByRole("button", { name: "Mark as lost" });
  // No reason picked yet: the confirm looks disabled and does nothing.
  assert.equal(confirm.getAttribute("aria-disabled"), "true");
  fireEvent.click(confirm);
  assert.deepEqual(calls, []);
  fireEvent.click(
    within(dialog).getByRole("button", { name: "Too expensive" }),
  );
  fireEvent.click(confirm);
  fireEvent.click(confirm);
  assert.deepEqual(calls, ["Too expensive"]);
  assert.equal(queryByRole("dialog"), null);
});

test("mark_lost_confirms: Cancel closes without calling", async () => {
  const calls = [];
  const { getByRole, queryByRole, within, fireEvent } = await mount(fixture(), {
    onMarkLost: (reason) => calls.push(reason),
  });
  fireEvent.click(getByRole("button", { name: "Mark as lost" }));
  fireEvent.click(
    within(getByRole("dialog")).getByRole("button", { name: "Cancel" }),
  );
  assert.equal(queryByRole("dialog"), null);
  assert.deepEqual(calls, []);
});

test("commission_row_optional: no commission, no line; with is optional too", async () => {
  const withRows = await mount(fixture());
  assert.ok(withRows.queryByText("If she gets the payment"));
  assert.ok(withRows.queryByText("10%, R50 a month"));
  withRows.unmount();

  const vm = fixture();
  vm.commission = undefined;
  vm.with = undefined;
  const bare = await mount(vm);
  assert.equal(bare.queryByText("If she gets the payment"), null);
  assert.equal(bare.queryByText("10%, R50 a month"), null);
  assert.equal(bare.queryByText("With"), null);
  assert.equal(bare.queryByText("With Lerato K."), null);
  assert.ok(bare.getByText("Stage"));
});

test("actions: Open chat and Make client call their handlers", async () => {
  const seen = [];
  const { getByRole, fireEvent } = await mount(fixture(), {
    onOpenChat: () => seen.push("chat"),
    onMakeClient: () => seen.push("client"),
  });
  fireEvent.click(getByRole("button", { name: "Open chat" }));
  fireEvent.click(getByRole("button", { name: "Make client" }));
  assert.deepEqual(seen, ["chat", "client"]);
});

test("note: Record activity goes to the note, a written note is sent once on leaving the field", async () => {
  const notes = [];
  const { getByRole, getByLabelText, fireEvent } = await mount(fixture(), {
    onNote: (text) => notes.push(text),
  });
  const note = getByLabelText("Note");
  fireEvent.click(getByRole("button", { name: "Record activity" }));
  assert.equal(dom.window.document.activeElement, note);
  fireEvent.blur(note);
  assert.deepEqual(notes, []);
  fireEvent.change(note, { target: { value: "  Called, will pay Friday.  " } });
  fireEvent.blur(note);
  fireEvent.blur(note);
  assert.deepEqual(notes, ["Called, will pay Friday."]);
  assert.equal(note.value, "");
});

test("stale_state: a reason that leaves the list can no longer be confirmed", async () => {
  const calls = [];
  const onMarkLost = (r) => calls.push(r);
  const { getByRole, within, fireEvent, rerender } = await mount(fixture(), {
    onMarkLost,
  });
  const { createElement } = await import("react");
  const { LeadScreen } = await import("./Lead.tsx");
  fireEvent.click(getByRole("button", { name: "Mark as lost" }));
  fireEvent.click(
    within(getByRole("dialog")).getByRole("button", { name: "Too expensive" }),
  );
  const vm = fixture();
  vm.lostReasons = ["Not interested", "Other"];
  rerender(createElement(LeadScreen, { vm, onMarkLost }));
  const dialog = getByRole("dialog");
  assert.equal(
    within(dialog).queryByRole("button", { name: "Too expensive" }),
    null,
  );
  fireEvent.click(within(dialog).getByRole("button", { name: "Mark as lost" }));
  assert.deepEqual(calls, []);
  assert.ok(getByRole("dialog"));
});

test("stale_state: another lead starts afresh, with no draft note and no open confirm", async () => {
  const notes = [];
  const onNote = (n) => notes.push(n);
  const { getByLabelText, getByRole, queryByRole, fireEvent, rerender } =
    await mount(fixture(), { onNote });
  const { createElement } = await import("react");
  const { LeadScreen } = await import("./Lead.tsx");
  fireEvent.change(getByLabelText("Note"), { target: { value: "Draft" } });
  fireEvent.click(getByRole("button", { name: "Mark as lost" }));
  assert.ok(getByRole("dialog"));
  const other = fixture();
  other.id = "l2";
  other.name = "Sunrise Upholstery";
  rerender(createElement(LeadScreen, { vm: other, onNote }));
  assert.equal(queryByRole("dialog"), null);
  assert.equal(getByLabelText("Note").value, "");
  fireEvent.blur(getByLabelText("Note"));
  assert.deepEqual(notes, []);
});
