// Behaviour of the Pipeline board: drag and keyboard moves, a refused move, the header line and the optional blocks.
// The look is checked by the board pixel check (pnpm -C desktop test:screens --grep Pipeline); this is what a person does.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";

import { JSDOM } from "jsdom";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});
const fixture = JSON.parse(
  readFileSync(
    fileURLToPath(
      new URL(
        "../../../../ui-refs/fixtures/admin/Pipeline.json",
        import.meta.url,
      ),
    ),
    "utf8",
  ),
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
  const { PipelineScreen } = await import("./Pipeline.tsx");
  return render(createElement(PipelineScreen, props));
}

async function tools() {
  const rtl = await import("@testing-library/react");
  // Plain DOM queries: getByRole walks the accessibility tree of the whole page, which takes minutes in jsdom.
  return {
    ...rtl,
    column: (name) =>
      rtl.screen.getByText(name, { selector: "h3" }).closest("section"),
  };
}

/** The titles of the page's sections (the nav has a "Keeping clients" heading of its own, so look at the h2s of the page). */
const sections = () =>
  [...document.querySelectorAll("main h2")].map((h) => h.textContent);

/** The card of a business inside a column. */
const cardIn = (within, name) =>
  within.getByText(name).closest("[draggable='true']");

const dataTransfer = () => {
  const store = new Map();
  return {
    effectAllowed: "all",
    dropEffect: "move",
    setData: (type, value) => store.set(type, value),
    getData: (type) => store.get(type) ?? "",
  };
};

test("drag_moves_card: dropping a card on another column calls onMove once", async () => {
  const calls = [];
  await draw({
    vm: vm(),
    onMove: async (id, to) => {
      calls.push([id, to]);
    },
  });
  const { fireEvent, waitFor, within, column } = await tools();
  const card = cardIn(within(column("Offer sent")), "TL Reupholstery");
  const transfer = dataTransfer();
  fireEvent.dragStart(card, { dataTransfer: transfer });
  fireEvent.dragOver(column("Lost"), { dataTransfer: transfer });
  fireEvent.drop(column("Lost"), { dataTransfer: transfer });
  await waitFor(() =>
    assert.ok(within(column("Lost")).getByText("TL Reupholstery")),
  );
  assert.deepEqual(calls, [["b2", "lost"]]);
  assert.ok(!within(column("Offer sent")).queryByText("TL Reupholstery"));
  // The counts follow the card.
  assert.ok(within(column("Offer sent")).getByText("845"));
  assert.ok(within(column("Lost")).getByText("149"));
});

test("drag_moves_card: dropping on the column it came from does nothing", async () => {
  const calls = [];
  await draw({ vm: vm(), onMove: async (...a) => calls.push(a) });
  const { fireEvent, within, column } = await tools();
  const card = cardIn(within(column("Offer sent")), "TL Reupholstery");
  const transfer = dataTransfer();
  fireEvent.dragStart(card, { dataTransfer: transfer });
  fireEvent.drop(column("Offer sent"), { dataTransfer: transfer });
  assert.deepEqual(calls, []);
});

test("drag_moves_card: the keyboard moves a card the same way (Space lifts, arrows choose, Space drops)", async () => {
  const calls = [];
  await draw({
    vm: vm(),
    onMove: async (id, to) => {
      calls.push([id, to]);
    },
  });
  const { fireEvent, waitFor, within, column } = await tools();
  const card = cardIn(within(column("Offer sent")), "TL Reupholstery");
  card.focus();
  fireEvent.keyDown(card, { key: " " });
  for (let step = 0; step < 5; step++)
    fireEvent.keyDown(card, { key: "ArrowRight" });
  // Choosing is not moving: nothing is sent until the drop.
  assert.deepEqual(calls, []);
  fireEvent.keyDown(card, { key: " " });
  await waitFor(() =>
    assert.ok(within(column("Lost")).getByText("TL Reupholstery")),
  );
  assert.deepEqual(calls, [["b2", "lost"]]);
});

test("drag_moves_card: Escape puts a lifted card down where it was, and the arrows stop at the ends", async () => {
  const calls = [];
  await draw({ vm: vm(), onMove: async (...a) => calls.push(a) });
  const { fireEvent, within, column } = await tools();
  const card = cardIn(within(column("Not contacted")), "Sunrise Upholstery");
  card.focus();
  fireEvent.keyDown(card, { key: " " });
  fireEvent.keyDown(card, { key: "ArrowLeft" });
  fireEvent.keyDown(card, { key: "ArrowLeft" });
  fireEvent.keyDown(card, { key: "Escape" });
  // The card is down again, so this arrow chooses nothing.
  fireEvent.keyDown(card, { key: "ArrowRight" });
  // Space lifts it afresh (on its own column) and the next Space drops it where it is: no move.
  fireEvent.keyDown(card, { key: " " });
  fireEvent.keyDown(card, { key: " " });
  assert.deepEqual(calls, []);
  assert.ok(within(column("Not contacted")).getByText("Sunrise Upholstery"));
});

test("drag_moves_card: the stage buttons move a card one stage back or on", async () => {
  const calls = [];
  await draw({
    vm: vm(),
    onMove: async (id, to) => {
      calls.push([id, to]);
    },
  });
  const { fireEvent, within, column } = await tools();
  const press = (stage, label) =>
    fireEvent.click(
      cardIn(within(column(stage)), "TL Reupholstery").querySelector(
        `button[aria-label="${label}"]`,
      ),
    );
  press("Offer sent", "Move to the next stage");
  // The card is now in the next column: the back button there sends it back to where it started.
  press("Said Build it", "Move back a stage");
  assert.deepEqual(calls, [
    ["b2", "said_build_it"],
    ["b2", "offer_sent"],
  ]);
});

test("rejected_move_restores: a refused move puts the card back where it was and says so", async () => {
  await draw({
    vm: vm(),
    onMove: async () => {
      throw new Error("not allowed");
    },
  });
  const { fireEvent, waitFor, within, column } = await tools();
  const before = within(column("Offer sent"))
    .getAllByText(/Upholstery|Funeral|Locksmith/)
    .map((n) => n.textContent);
  const card = cardIn(within(column("Offer sent")), "TL Reupholstery");
  const transfer = dataTransfer();
  fireEvent.dragStart(card, { dataTransfer: transfer });
  fireEvent.drop(column("Paying"), { dataTransfer: transfer });
  // Shown in the new column at once, then restored when the move is refused.
  await waitFor(() =>
    assert.ok(!within(column("Paying")).queryByText("TL Reupholstery")),
  );
  const after = within(column("Offer sent"))
    .getAllByText(/Upholstery|Funeral|Locksmith/)
    .map((n) => n.textContent);
  assert.deepEqual(after, before, "same cards in the same order");
  assert.ok(within(column("Offer sent")).getByText("846"));
  assert.ok(within(column("Paying")).getByText("42"));
  assert.ok(
    document
      .querySelector('[role="alert"]')
      .textContent.includes(
        "Could not move TL Reupholstery. It is back in Offer sent.",
      ),
  );
});

test("header_line: the total and the monthly value, and each column's count and lines", async () => {
  await draw({ vm: vm() });
  const { screen, within, column } = await tools();
  assert.ok(screen.getByText("53 in the pipeline, worth R26,500 a month"));
  const offer = within(column("Offer sent"));
  assert.ok(offer.getByText("846"));
  assert.ok(offer.getByText("15% move on"));
  assert.ok(offer.getByText("14 stuck"));
  assert.ok(offer.getByText("842 more"));
  assert.ok(within(column("Not contacted")).getByText("1,020"));
  assert.ok(within(column("Paying")).getByText("9 joined this month"));
  assert.ok(!within(column("Said Build it")).queryByText(/more$/));
  assert.ok(!within(column("Lost")).queryByText(/stuck|move on/));
  assert.deepEqual(
    [...document.querySelectorAll("h3")].map((h) => h.textContent),
    [
      "Not contacted",
      "Offer sent",
      "Said Build it",
      "Preview sent",
      "Opened, not paying",
      "Paying",
      "Lost",
    ],
  );
});

test("later_blocks_hidden: with keeping null there is no Keeping clients block and no gap", async () => {
  const { container } = await draw({
    vm: vm({ keeping: null, whereTheyStop: null, stuck: null }),
  });
  for (const text of [
    "Keeping clients",
    "Still paying, by the month they joined",
    "Why they left",
    "At risk now",
    "Where they stop",
    "Stuck right now",
  ])
    assert.ok(!sections().includes(text), text);
  // The page column spaces its children with a gap, so an empty wrapper would leave a hole: there must be none.
  const main = container.querySelector("main");
  for (const child of main.children)
    assert.ok(
      child.textContent.trim().length > 0,
      "an empty block is left in the page",
    );
  // The rest of the page is still there.
  assert.ok(sections().includes("Getting clients"));
  assert.ok(sections().includes("By campaign"));
});

test("later_blocks_hidden: the blocks are drawn when present", async () => {
  await draw({ vm: vm() });
  for (const text of [
    "Keeping clients",
    "Still paying, by the month they joined",
    "Why they left",
    "At risk now",
    "Where they stop",
    "Stuck right now",
  ])
    assert.ok(sections().includes(text), text);
});

test("filters and cards report what was chosen", async () => {
  const filters = [];
  const opened = [];
  await draw({
    vm: vm(),
    onFilter: (id) => filters.push(id),
    onOpenCard: (id) => opened.push(id),
  });
  const { fireEvent, screen, within, column } = await tools();
  fireEvent.click(screen.getByText("Last 30 days").closest("button"));
  fireEvent.click(screen.getByText("Everyone").closest("button"));
  assert.deepEqual(filters, ["range", "owner"]);
  fireEvent.click(within(column("Paying")).getByText("Nomsa Beauty"));
  const card = cardIn(within(column("Lost")), "Ace Tyres");
  fireEvent.keyDown(card, { key: "Enter" });
  assert.deepEqual(opened, ["f2", "g1"]);
});

// ---- Fix round 1: races, optimistic state, focus, the empty "more" link, a new view model ----

/** A promise the test settles by hand, so two moves can be in flight at once. */
const deferred = () => {
  let resolve;
  let reject;
  const promise = new Promise((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
};

/** An onMove whose answers the test gives one by one, in the order it likes. */
const slowMoves = () => {
  const pending = [];
  return {
    pending,
    onMove: () => {
      const d = deferred();
      pending.push(d);
      return d.promise;
    },
  };
};

const press = (fireEvent, within, column, stage, name, label) =>
  fireEvent.click(
    cardIn(within(column(stage)), name).querySelector(
      `button[aria-label="${label}"]`,
    ),
  );
const NEXT = "Move to the next stage";

const alertText = () =>
  document.querySelector('[role="alert"]')?.textContent ?? "";

test("rejected_move_restores: two quick moves, both refused (in order), put the card back in its ORIGINAL column and name it", async () => {
  const { pending, onMove } = slowMoves();
  await draw({ vm: vm(), onMove });
  const { fireEvent, waitFor, within, column } = await tools();
  press(fireEvent, within, column, "Offer sent", "TL Reupholstery", NEXT);
  press(fireEvent, within, column, "Said Build it", "TL Reupholstery", NEXT);
  assert.equal(pending.length, 2);
  assert.ok(within(column("Preview sent")).getByText("TL Reupholstery"));
  pending[0].reject(new Error("down"));
  pending[1].reject(new Error("down"));
  await waitFor(() =>
    assert.ok(within(column("Offer sent")).queryByText("TL Reupholstery")),
  );
  assert.ok(!within(column("Said Build it")).queryByText("TL Reupholstery"));
  assert.ok(!within(column("Preview sent")).queryByText("TL Reupholstery"));
  assert.ok(alertText().includes("It is back in Offer sent."), alertText());
  // The counts are back too.
  assert.ok(within(column("Offer sent")).getByText("846"));
  assert.ok(within(column("Said Build it")).getByText("2"));
});

test("rejected_move_restores: the same when the second refusal arrives first", async () => {
  const { pending, onMove } = slowMoves();
  await draw({ vm: vm(), onMove });
  const { fireEvent, waitFor, within, column } = await tools();
  press(fireEvent, within, column, "Offer sent", "TL Reupholstery", NEXT);
  press(fireEvent, within, column, "Said Build it", "TL Reupholstery", NEXT);
  pending[1].reject(new Error("down"));
  pending[0].reject(new Error("down"));
  await waitFor(() =>
    assert.ok(within(column("Offer sent")).queryByText("TL Reupholstery")),
  );
  assert.ok(alertText().includes("It is back in Offer sent."), alertText());
});

test("rejected_move_restores: first move accepted, second refused: the card stays where the first put it", async () => {
  const { pending, onMove } = slowMoves();
  await draw({ vm: vm(), onMove });
  const { fireEvent, waitFor, within, column } = await tools();
  press(fireEvent, within, column, "Offer sent", "TL Reupholstery", NEXT);
  press(fireEvent, within, column, "Said Build it", "TL Reupholstery", NEXT);
  pending[0].resolve();
  pending[1].reject(new Error("stage_changed"));
  await waitFor(() =>
    assert.ok(within(column("Said Build it")).queryByText("TL Reupholstery")),
  );
  assert.ok(alertText().includes("It is back in Said Build it."), alertText());
  assert.ok(!within(column("Preview sent")).queryByText("TL Reupholstery"));
});

test("a move shows in the new column at once, before the server answers", async () => {
  const { pending, onMove } = slowMoves();
  await draw({ vm: vm(), onMove });
  const { fireEvent, waitFor, within, column } = await tools();
  press(fireEvent, within, column, "Offer sent", "TL Reupholstery", NEXT);
  assert.ok(within(column("Said Build it")).getByText("TL Reupholstery"));
  assert.ok(!within(column("Offer sent")).queryByText("TL Reupholstery"));
  pending[0].resolve();
  await waitFor(() =>
    assert.ok(within(column("Said Build it")).queryByText("TL Reupholstery")),
  );
  assert.equal(alertText(), "");
});

test("rejected_move_restores: a refused keyboard move goes back too, with focus on the card", async () => {
  await draw({
    vm: vm(),
    onMove: async () => {
      throw new Error("no");
    },
  });
  const { fireEvent, waitFor, within, column } = await tools();
  const card = cardIn(within(column("Offer sent")), "TL Reupholstery");
  card.focus();
  fireEvent.keyDown(card, { key: " " });
  fireEvent.keyDown(card, { key: "ArrowRight" });
  fireEvent.keyDown(card, { key: " " });
  await waitFor(() =>
    assert.ok(within(column("Offer sent")).queryByText("TL Reupholstery")),
  );
  assert.ok(alertText().includes("It is back in Offer sent."), alertText());
  assert.equal(document.activeElement?.dataset?.card, "b2");
});

test("drag_moves_card: focus stays on the moved card after a stage button is pressed", async () => {
  await draw({ vm: vm(), onMove: async () => {} });
  const { fireEvent, within, column } = await tools();
  const button = cardIn(
    within(column("Offer sent")),
    "TL Reupholstery",
  ).querySelector(`button[aria-label="${NEXT}"]`);
  button.focus();
  assert.equal(document.activeElement, button);
  fireEvent.click(button);
  assert.equal(document.activeElement?.dataset?.card, "b2");
  assert.ok(within(column("Said Build it")).getByText("TL Reupholstery"));
});

test("drag_moves_card: Space on a stage button does not lift the card", async () => {
  const calls = [];
  await draw({ vm: vm(), onMove: async (...a) => calls.push(a) });
  const { fireEvent, within, column } = await tools();
  const card = cardIn(within(column("Offer sent")), "TL Reupholstery");
  const button = card.querySelector(`button[aria-label="${NEXT}"]`);
  fireEvent.keyDown(button, { key: " " });
  fireEvent.keyDown(card, { key: "ArrowRight" });
  fireEvent.keyDown(card, { key: " " });
  // The arrow reached a card that was not lifted, and this Space only lifts it: nothing moved.
  assert.deepEqual(calls, []);
  assert.ok(within(column("Offer sent")).getByText("TL Reupholstery"));
});

test("a lane with nothing hidden keeps the board's empty 'more' row (18px of the lane's height), and it is no tab stop", async () => {
  await draw({ vm: vm() });
  const { column } = await tools();
  const lane = column("Said Build it");
  const last = lane.lastElementChild;
  assert.equal(last.textContent, "");
  assert.equal(last.getAttribute("aria-hidden"), "true");
  assert.equal(lane.querySelectorAll("a").length, 0);
  // A lane with hidden cards ends in the real link.
  assert.equal(column("Offer sent").lastElementChild.textContent, "842 more");
});

test("a new view model replaces the cards moved here, and a late refusal for the old one changes nothing", async () => {
  const { pending, onMove } = slowMoves();
  const view = await draw({ vm: vm(), onMove });
  const { createElement } = await import("react");
  const { PipelineScreen } = await import("./Pipeline.tsx");
  const { act, fireEvent, within, column } = await tools();
  press(fireEvent, within, column, "Offer sent", "TL Reupholstery", NEXT);
  assert.ok(within(column("Said Build it")).getByText("TL Reupholstery"));
  // Fresh data: the server has the card in Preview sent (neither where it was nor where this admin sent it).
  const fresh = vm();
  const [card] = fresh.columns[1].cards.splice(1, 1);
  fresh.columns[3].cards.push(card);
  assert.equal(card.id, "b2");
  view.rerender(createElement(PipelineScreen, { vm: fresh, onMove }));
  assert.ok(within(column("Preview sent")).getByText("TL Reupholstery"));
  // The late refusal of the old move settles. A wrong restore would put the card back in Offer sent.
  await act(async () => {
    pending[0].reject(new Error("late"));
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
  assert.ok(within(column("Preview sent")).getByText("TL Reupholstery"));
  assert.ok(!within(column("Offer sent")).queryByText("TL Reupholstery"));
  assert.ok(!within(column("Said Build it")).queryByText("TL Reupholstery"));
  assert.equal(alertText(), "");
});

test("rejected_move_restores: both moves accepted, answers in reverse order: the card stays in the later column", async () => {
  const { pending, onMove } = slowMoves();
  await draw({ vm: vm(), onMove });
  const { act, fireEvent, within, column } = await tools();
  press(fireEvent, within, column, "Offer sent", "TL Reupholstery", NEXT);
  press(fireEvent, within, column, "Said Build it", "TL Reupholstery", NEXT);
  assert.ok(within(column("Preview sent")).getByText("TL Reupholstery"));
  await act(async () => {
    pending[1].resolve();
    pending[0].resolve();
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
  assert.ok(within(column("Preview sent")).getByText("TL Reupholstery"));
  assert.ok(!within(column("Said Build it")).queryByText("TL Reupholstery"));
  assert.equal(alertText(), "");
});
