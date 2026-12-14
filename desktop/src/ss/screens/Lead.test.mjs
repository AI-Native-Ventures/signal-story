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
  const { getByRole, queryByRole, within, fireEvent, act } = await mount(
    fixture(),
    {
      onMarkLost: (reason) => calls.push(reason),
    },
  );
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
  // The confirm closes once the answer lands (a rejection would keep it open instead). Flushed with act: the
  // close lands in a microtask after the click, which waitFor does not observe in this harness.
  await act(async () => {});
  assert.equal(queryByRole("dialog"), null);
});

test("mark_lost_confirms: a rejected onMarkLost keeps the confirm open with the reason shown", async () => {
  const { getByRole, within, fireEvent, waitFor } = await mount(fixture(), {
    onMarkLost: async () => {
      throw new Error("Your role cannot mark leads as lost.");
    },
  });
  fireEvent.click(getByRole("button", { name: "Mark as lost" }));
  const dialog = getByRole("dialog");
  fireEvent.click(
    within(dialog).getByRole("button", { name: "Too expensive" }),
  );
  fireEvent.click(within(dialog).getByRole("button", { name: "Mark as lost" }));
  await waitFor(() =>
    assert.ok(within(dialog).getByRole("alert")),
  );
  assert.ok(dialog.textContent.includes("Your role cannot mark leads as lost."));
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

/** A promise the test settles by hand. */
function deferred() {
  let resolve;
  let reject;
  const promise = new Promise((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const typed = (rtl, text) =>
  rtl.fireEvent.change(rtl.getByLabelText("Note"), { target: { value: text } });

test("note: Record activity with an empty note focuses it and records nothing", async () => {
  const notes = [];
  const view = await mount(fixture(), { onNote: (text) => notes.push(text) });
  const { getByRole, getByLabelText, fireEvent } = view;
  fireEvent.click(getByRole("button", { name: "Record activity" }));
  assert.equal(dom.window.document.activeElement, getByLabelText("Note"));
  typed(view, "   ");
  fireEvent.click(getByRole("button", { name: "Record activity" }));
  assert.deepEqual(notes, []);
});

test("note: Record activity with text records the trimmed note once; leaving the field records nothing", async () => {
  const notes = [];
  const view = await mount(fixture(), { onNote: (text) => notes.push(text) });
  const { getByRole, getByLabelText, fireEvent, act } = view;
  const note = getByLabelText("Note");
  typed(view, "  Called, will pay Friday.  ");
  // Leaving the field (alt-tab, a click elsewhere) does not split or send the note.
  fireEvent.blur(note);
  assert.deepEqual(notes, []);
  assert.equal(note.value, "  Called, will pay Friday.  ");
  await act(async () => {
    fireEvent.click(getByRole("button", { name: "Record activity" }));
  });
  assert.deepEqual(notes, ["Called, will pay Friday."]);
  assert.equal(note.value, "");
});

test("note: Cmd+Enter and Ctrl+Enter in the note record it; a plain Enter does not", async () => {
  const notes = [];
  const view = await mount(fixture(), { onNote: (text) => notes.push(text) });
  const { getByLabelText, fireEvent, act } = view;
  const note = getByLabelText("Note");
  typed(view, "One");
  fireEvent.keyDown(note, { key: "Enter" });
  assert.deepEqual(notes, []);
  await act(async () => {
    fireEvent.keyDown(note, { key: "Enter", metaKey: true });
  });
  typed(view, "Two");
  await act(async () => {
    fireEvent.keyDown(note, { key: "Enter", ctrlKey: true });
  });
  assert.deepEqual(notes, ["One", "Two"]);
  fireEvent.keyDown(note, { key: "Enter", metaKey: true });
  assert.deepEqual(notes, ["One", "Two"]);
});

test("note: the field clears only when onNote resolves", async () => {
  const gate = deferred();
  const notes = [];
  const view = await mount(fixture(), {
    onNote: (text) => {
      notes.push(text);
      return gate.promise;
    },
  });
  const { getByRole, getByLabelText, fireEvent, act } = view;
  typed(view, "Slow note");
  await act(async () => {
    fireEvent.click(getByRole("button", { name: "Record activity" }));
  });
  assert.equal(getByLabelText("Note").value, "Slow note");
  // While it is on its way a second press does not send it again.
  await act(async () => {
    fireEvent.keyDown(getByLabelText("Note"), { key: "Enter", ctrlKey: true });
  });
  assert.deepEqual(notes, ["Slow note"]);
  await act(async () => {
    gate.resolve();
  });
  assert.equal(getByLabelText("Note").value, "");
});

test("note: when onNote rejects the text stays and an error shows; the next try can succeed", async () => {
  let fail = true;
  const notes = [];
  const view = await mount(fixture(), {
    onNote: async (text) => {
      notes.push(text);
      if (fail) throw new Error("offline");
    },
  });
  const { getByRole, getByLabelText, queryByText, getByText, fireEvent, act } =
    view;
  const error = "The note was not saved. Your text is still here, try again.";
  typed(view, "Keep me");
  await act(async () => {
    fireEvent.click(getByRole("button", { name: "Record activity" }));
  });
  assert.equal(getByLabelText("Note").value, "Keep me");
  assert.ok(getByText(error));
  fail = false;
  await act(async () => {
    fireEvent.click(getByRole("button", { name: "Record activity" }));
  });
  assert.deepEqual(notes, ["Keep me", "Keep me"]);
  assert.equal(getByLabelText("Note").value, "");
  assert.equal(queryByText(error), null);
});

test("note: typing again takes the error away", async () => {
  const view = await mount(fixture(), {
    onNote: async () => {
      throw new Error("offline");
    },
  });
  const { getByRole, queryByText, fireEvent, act } = view;
  const error = "The note was not saved. Your text is still here, try again.";
  typed(view, "x");
  await act(async () => {
    fireEvent.click(getByRole("button", { name: "Record activity" }));
  });
  assert.ok(queryByText(error));
  typed(view, "xy");
  assert.equal(queryByText(error), null);
});

test("note_never_lost: a draft is sent through its own lead's onNote when the screen unmounts", async () => {
  const notes = [];
  const view = await mount(fixture(), { onNote: (text) => notes.push(text) });
  typed(view, "  Half a thought  ");
  view.unmount();
  assert.deepEqual(notes, ["Half a thought"]);
});

test("note_never_lost: an empty draft sends nothing on unmount, and a recorded note is not sent again", async () => {
  const notes = [];
  const view = await mount(fixture(), { onNote: (text) => notes.push(text) });
  typed(view, "Done");
  await view.act(async () => {
    view.fireEvent.click(view.getByRole("button", { name: "Record activity" }));
  });
  view.unmount();
  assert.deepEqual(notes, ["Done"]);

  const quiet = await mount(fixture(), { onNote: (text) => notes.push(text) });
  quiet.unmount();
  assert.deepEqual(notes, ["Done"]);
});

test("note_never_lost: a note still being recorded is not sent a second time on unmount", async () => {
  const gate = deferred();
  const notes = [];
  const view = await mount(fixture(), {
    onNote: (text) => {
      notes.push(text);
      return gate.promise;
    },
  });
  typed(view, "In flight");
  await view.act(async () => {
    view.fireEvent.click(view.getByRole("button", { name: "Record activity" }));
  });
  view.unmount();
  assert.deepEqual(notes, ["In flight"]);
});

test("note_never_lost: when the lead changes the draft goes to the OLD lead's onNote, never the new one's", async () => {
  const oldNotes = [];
  const newNotes = [];
  const view = await mount(fixture(), { onNote: (n) => oldNotes.push(n) });
  const { createElement } = await import("react");
  const { LeadScreen } = await import("./Lead.tsx");
  typed(view, "For Bravo");
  const other = fixture();
  other.id = "l2";
  other.name = "Sunrise Upholstery";
  view.rerender(
    createElement(LeadScreen, { vm: other, onNote: (n) => newNotes.push(n) }),
  );
  assert.deepEqual(oldNotes, ["For Bravo"]);
  assert.deepEqual(newNotes, []);
  assert.equal(view.getByLabelText("Note").value, "");
});

test("note_never_lost: the flush uses the lead's latest handler, not the one from the first render", async () => {
  const first = [];
  const latest = [];
  const view = await mount(fixture(), { onNote: (n) => first.push(n) });
  const { createElement } = await import("react");
  const { LeadScreen } = await import("./Lead.tsx");
  typed(view, "Late note");
  view.rerender(
    createElement(LeadScreen, {
      vm: fixture(),
      onNote: (n) => latest.push(n),
    }),
  );
  view.unmount();
  assert.deepEqual(first, []);
  assert.deepEqual(latest, ["Late note"]);
});

test("timeline_order: two equal entries both show", async () => {
  const vm = fixture();
  const entry = {
    at: "2026-12-09T09:00:00+02:00",
    text: "Opened the preview.",
  };
  vm.timeline = [entry, { ...entry }];
  const errors = [];
  const original = console.error;
  console.error = (...args) => errors.push(args.join(" "));
  try {
    const { getByRole } = await mount(vm);
    const list = getByRole("list", { name: "Conversation timeline" });
    assert.equal(list.querySelectorAll("li").length, 2);
  } finally {
    console.error = original;
  }
  // React reports colliding keys with a console error.
  assert.deepEqual(
    errors.filter((e) => e.includes("same key")),
    [],
  );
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

test("stale_state: another lead starts afresh, with an empty note and no open confirm", async () => {
  const onNote = () => {};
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
});
