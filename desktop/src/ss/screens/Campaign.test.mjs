// admin/Campaign behaviour: tabs with counts, the selection bar, the band the view model carries, the budget line and
// the confirm before "Cancel search". The pixels and the exact copy are checked by `pnpm test:screens` (the visual entry
// { board: "admin/Campaign", route: "/discovery/campaigns/c1" }); this file checks what a picture cannot.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";

import { JSDOM } from "jsdom";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixture = JSON.parse(
  readFileSync(
    path.resolve(here, "../../../../ui-refs/fixtures/admin/Campaign.json"),
    "utf8",
  ),
);
const vmWith = (patch) => ({ ...structuredClone(fixture), ...patch });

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
    IS_REACT_ACT_ENVIRONMENT: true,
  });
  dom.window.matchMedia = () => ({
    matches: false,
    addEventListener() {},
    removeEventListener() {},
  });
});

afterEach(async () => {
  const { cleanup } = await import("@testing-library/react");
  cleanup();
});

after(() => dom.window.close());

async function draw(vm, handlers = {}) {
  const React = await import("react");
  const { render, within, fireEvent } = await import("@testing-library/react");
  const { CampaignScreen } = await import("./Campaign.tsx");
  const view = render(React.createElement(CampaignScreen, { vm, ...handlers }));
  return { ...view, within, fireEvent, body: within(document.body) };
}

const text = (el) => el.textContent.replace(/\s+/g, " ").trim();

test("prospect_tabs: the four slices show their counts", async () => {
  const { body } = await draw(fixture);
  const chips = body
    .getAllByRole("button", { pressed: undefined })
    .filter((b) => b.hasAttribute("aria-pressed"))
    .map(text);
  for (const label of [
    "All prospects412",
    "Strong fit, 85 and up231",
    "Accepted leads380",
    "Not yet accepted32",
  ]) {
    assert.ok(
      chips.includes(label),
      `missing ${label} in ${chips.join(" | ")}`,
    );
  }
});

test("selection_bar: three ticked rows show the bar and Accept emits the three ids once", async () => {
  const accepted = [];
  const selected = [];
  const { body, fireEvent } = await draw(vmWith({ selectedIds: [] }), {
    onAccept: (ids) => accepted.push(ids),
    onSelect: (ids) => selected.push(ids),
  });
  assert.equal(body.queryByText("3 prospects selected"), null);
  const boxes = body.getAllByRole("checkbox");
  // boxes[0] is "select all"; then one per row (p1 .. p7).
  fireEvent.click(boxes[1]);
  fireEvent.click(boxes[2]);
  fireEvent.click(boxes[4]);
  assert.ok(body.getByText("3 prospects selected"));
  assert.ok(body.getByText("Clear selection"));
  assert.ok(body.getByText("Discuss with Scout"));
  assert.deepEqual(selected.at(-1), ["p1", "p2", "p4"]);
  fireEvent.click(body.getByText("Accept as leads"));
  assert.deepEqual(accepted, [["p1", "p2", "p4"]]);
});

test("selection_bar: Clear selection empties it", async () => {
  const { body, fireEvent } = await draw(fixture);
  assert.ok(body.getByText("3 prospects selected"));
  fireEvent.click(body.getByText("Clear selection"));
  assert.equal(body.queryByText("3 prospects selected"), null);
});

test("band_comes_from_vm: 86 reads Strong fit and 81 reads Possible fit, and the screen never recomputes it", async () => {
  const { body } = await draw(fixture);
  const row = (name) => body.getByText(name).closest("tr");
  assert.match(text(row("Sizwe Auto Trim")), /86\s*Strong fit/);
  assert.match(text(row("Mfura Upholstery")), /81\s*Possible fit/);
  // The same numbers with the bands swapped: the screen follows the view model, not the number.
  const swapped = vmWith({
    rows: fixture.rows.map((r) =>
      r.id === "p5"
        ? { ...r, band: "possible" }
        : r.id === "p6"
          ? { ...r, band: "strong" }
          : r,
    ),
  });
  const again = await draw(swapped);
  const rowAgain = (name) => again.body.getAllByText(name).at(-1).closest("tr");
  assert.match(text(rowAgain("Sizwe Auto Trim")), /86\s*Possible fit/);
  assert.match(text(rowAgain("Mfura Upholstery")), /81\s*Strong fit/);
});

test("budget_line: R310 of R400, and Cancel search asks before it calls onCancel", async () => {
  let cancelled = 0;
  const { body, fireEvent } = await draw(fixture, {
    onCancel: () => {
      cancelled += 1;
    },
  });
  assert.ok(body.getByText("R310 of R400"));
  fireEvent.click(body.getByText("Cancel search"));
  const dialog = body.getByRole("dialog");
  assert.equal(cancelled, 0, "nothing is cancelled before the confirm");
  const confirm = [...dialog.querySelectorAll("button")].find(
    (b) => text(b) === "Cancel search",
  );
  assert.ok(confirm, "the confirm button is in the dialog");
  fireEvent.click(confirm);
  assert.equal(cancelled, 1);
});

test("budget_line: Keep searching closes the dialog without cancelling", async () => {
  let cancelled = 0;
  const { body, fireEvent } = await draw(fixture, {
    onCancel: () => {
      cancelled += 1;
    },
  });
  fireEvent.click(body.getByText("Cancel search"));
  fireEvent.click(body.getByText("Keep searching"));
  assert.equal(body.queryByRole("dialog"), null);
  assert.equal(cancelled, 0);
});
