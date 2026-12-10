// admin/TrialReview (P5-T18): the trial as drawn, an owner who has not tapped, the two decisions (once each, with the note),
// the chat and person buttons, and the note following the model.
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
  JSON.parse(readFileSync(path.join(fixtures, "TrialReview.json"), "utf8"));
const flush = async () => {
  const { act } = await import("@testing-library/react");
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
};

async function show(props = {}, vm = fixture()) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { TrialReviewScreen } = await import("./TrialReview.tsx");
  const make = (p, v) =>
    createElement(TrialReviewScreen, { vm: v, ...props, ...p });
  const view = rtl.render(make({}, vm));
  return { ...rtl, rerender: (v, p = {}) => view.rerender(make(p, v)) };
}

test("draws the trial as the board does", async () => {
  const { screen } = await show();
  assert.ok(screen.getByText("Katlehong. 3 of 5 trial calls done."));
  assert.ok(screen.getByRole("button", { name: "End her trial" }));
  assert.ok(screen.getByRole("button", { name: "Pass her now" }));
  const table = screen.getByRole("table", { name: "Trial calls" });
  assert.equal(table.querySelectorAll("tbody tr").length, 3);
  assert.ok(screen.getByText("Wants a change first"));
  assert.equal(screen.getAllByText("Helpful").length, 2);
  assert.equal(screen.getAllByRole("button", { name: "Open chat" }).length, 3);
  assert.ok(screen.getByText("How a trial is judged"));
  assert.ok(screen.getByText("Also on trial"));
  assert.ok(screen.getByText("Still in training"));
});

test("an owner who has not tapped shows Not asked yet, never a cross", async () => {
  const vm = fixture();
  vm.calls[2].ownerSaid = "not_asked";
  vm.calls[2].ownerOpenedLink = false;
  const { screen } = await show({}, vm);
  assert.ok(screen.getByText("Not asked yet"));
  assert.equal(screen.getAllByText("Helpful").length, 1);
  const row = screen.getByText("Kwa Mzi Tyres").closest("tr");
  // Nothing is drawn as a tick or a cross in the "opened the link" cell: only hidden words for a screen reader.
  assert.equal(row.querySelectorAll('[role="img"]').length, 1);
  assert.equal(row.textContent.includes("✕"), false);
  assert.equal(row.textContent.includes("×"), false);
});

test("the note is addressed to her and starts from the model", async () => {
  const { screen } = await show();
  const note = screen.getByLabelText("Note to Ayanda, shown in her app");
  assert.equal(note.value, fixture().note);
});

test("typing a note reports it and Pass her now sends it", async () => {
  const seen = [];
  const passed = [];
  const { screen, fireEvent } = await show({
    onNoteChange: (n) => seen.push(n),
    onPass: (d) => passed.push(d),
  });
  const note = screen.getByLabelText("Note to Ayanda, shown in her app");
  fireEvent.change(note, { target: { value: "Well done." } });
  assert.deepEqual(seen, ["Well done."]);
  fireEvent.click(screen.getByRole("button", { name: "Pass her now" }));
  await flush();
  assert.deepEqual(passed, [{ entrepreneurId: "ayanda", note: "Well done." }]);
});

test("Pass her now posts once however often it is pressed while it is in flight", async () => {
  let calls = 0;
  let release;
  const { screen, fireEvent } = await show({
    onPass: () => {
      calls += 1;
      return new Promise((resolve) => {
        release = resolve;
      });
    },
  });
  const pass = screen.getByRole("button", { name: "Pass her now" });
  fireEvent.click(pass);
  fireEvent.click(pass);
  fireEvent.click(pass);
  assert.equal(calls, 1);
  // While it is in flight End her trial cannot be sent either.
  fireEvent.click(screen.getByRole("button", { name: "End her trial" }));
  assert.equal(calls, 1);
  release();
  await flush();
});

test("End her trial sends the end with the note, and a refusal says so and can be tried again", async () => {
  const ended = [];
  let fail = true;
  const { screen, fireEvent } = await show({
    onEnd: (d) => {
      ended.push(d);
      if (fail) throw new Error("no");
    },
  });
  const originalError = console.error;
  console.error = () => {};
  fireEvent.click(screen.getByRole("button", { name: "End her trial" }));
  await flush();
  console.error = originalError;
  assert.equal(ended.length, 1);
  assert.ok(screen.getByText("That did not go through. Try again."));
  fail = false;
  fireEvent.click(screen.getByRole("button", { name: "End her trial" }));
  await flush();
  assert.equal(ended.length, 2);
  assert.equal(screen.queryByText("That did not go through. Try again."), null);
  assert.equal(ended[1].note, fixture().note);
});

test("Open chat and Open call back with the row", async () => {
  const chats = [];
  const people = [];
  const { screen, fireEvent } = await show({
    onOpenChat: (id) => chats.push(id),
    onOpenPerson: (id) => people.push(id),
  });
  fireEvent.click(screen.getAllByRole("button", { name: "Open chat" })[1]);
  assert.deepEqual(chats, ["call-2"]);
  fireEvent.click(screen.getByRole("button", { name: "Open" }));
  assert.deepEqual(people, ["musa"]);
});

test("a new model replaces the note; the same note in a new object leaves typing alone", async () => {
  const { screen, fireEvent, rerender } = await show();
  const label = "Note to Ayanda, shown in her app";
  fireEvent.change(screen.getByLabelText(label), { target: { value: "Mine" } });
  rerender(fixture());
  assert.equal(screen.getByLabelText(label).value, "Mine");
  const next = fixture();
  next.note = "From the server";
  rerender(next);
  assert.equal(screen.getByLabelText(label).value, "From the server");
});

test("others on trial: a person with calls shows done of total and a waiting count", async () => {
  const vm = fixture();
  vm.alsoOnTrial.push({
    id: "nandi",
    name: "Nandi P.",
    initials: "NP",
    place: "Tembisa",
    callsDone: { done: 2, total: 5 },
    waiting: 2,
  });
  const { screen } = await show({}, vm);
  assert.ok(screen.getByText("2 of 5"));
  const row = screen.getByText("Nandi P.").closest("tr");
  assert.ok(row.textContent.includes("2 of 5"));
  assert.equal(row.querySelectorAll("td")[2].textContent, "2");
});
