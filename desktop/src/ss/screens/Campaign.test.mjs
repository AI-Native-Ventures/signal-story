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
  // `show` hands the same screen a new view model, as the app does after a filter or a page change.
  const show = (next) =>
    view.rerender(
      React.createElement(CampaignScreen, { vm: next, ...handlers }),
    );
  return { ...view, show, within, fireEvent, body: within(document.body) };
}

const text = (el) => el.textContent.replace(/\s+/g, " ").trim();

test("prospect_tabs: the four slices show their counts", async () => {
  const { body } = await draw(fixture);
  const group = body.getByRole("group", { name: "Prospect filter" });
  const chips = [...group.querySelectorAll("button[aria-pressed]")].map(text);
  assert.equal(chips.length, 4);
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
    (b) => text(b) === "Yes, cancel search",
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

const rowsOf = (...ids) => fixture.rows.filter((r) => ids.includes(r.id));

test("selection_follows_rows: after a filter or page change the bar counts only rows on screen and Accept emits only those", async () => {
  const accepted = [];
  const reported = [];
  const { body, fireEvent, show } = await draw(fixture, {
    onAccept: (ids) => accepted.push(ids),
    onSelect: (ids) => reported.push(ids),
  });
  assert.ok(body.getByText("3 prospects selected"));
  assert.deepEqual(reported, [], "nothing is reported before anything changes");
  // A new page: only p4 of the three ticked rows is still shown. The view model's selectedIds is unchanged.
  show(vmWith({ rows: rowsOf("p3", "p4", "p5") }));
  assert.ok(body.getByText("1 prospect selected"));
  assert.equal(body.queryByText("3 prospects selected"), null);
  assert.deepEqual(
    reported,
    [["p4"]],
    "the parent is told the selection shrank",
  );
  fireEvent.click(body.getByText("Accept as leads"));
  assert.deepEqual(accepted, [["p4"]]);
  // A page with none of them: no bar at all, the parent is told it is empty, and the dropped ids do not come back
  // when the old rows return (the view model still lists the same ids).
  show(vmWith({ rows: rowsOf("p6", "p7") }));
  assert.equal(body.queryByText("Accept as leads"), null);
  assert.deepEqual(reported.at(-1), []);
  show(fixture);
  assert.equal(body.queryByText("Accept as leads"), null);
  for (const box of body.getAllByRole("checkbox"))
    assert.equal(box.getAttribute("aria-checked"), "false");
});

test("selection follows vm.selectedIds when the view model changes them", async () => {
  const { body, show } = await draw(fixture);
  assert.ok(body.getByText("3 prospects selected"));
  show(vmWith({ selectedIds: ["p3"] }));
  assert.ok(body.getByText("1 prospect selected"));
  assert.equal(
    body
      .getByRole("checkbox", { name: "Select Bravo Upholstery" })
      .getAttribute("aria-checked"),
    "true",
  );
  show(vmWith({ selectedIds: [] }));
  assert.equal(body.queryByText("Accept as leads"), null);
});

test("a new array with the same ids does not wipe the admin's ticks", async () => {
  const { body, fireEvent, show } = await draw(vmWith({ selectedIds: [] }));
  fireEvent.click(
    body.getByRole("checkbox", { name: "Select Bravo Upholstery" }),
  );
  assert.ok(body.getByText("1 prospect selected"));
  show(vmWith({ selectedIds: [] }));
  assert.ok(body.getByText("1 prospect selected"));
});

test("Picked search tags, Sort and Export call their handlers", async () => {
  const calls = [];
  const { body, fireEvent } = await draw(fixture, {
    onPill: (tag) => calls.push(["pill", tag]),
    onSort: () => calls.push(["sort"]),
    onExport: () => calls.push(["export"]),
  });
  fireEvent.click(body.getByRole("button", { name: "Car upholstery" }));
  fireEvent.click(body.getByRole("button", { name: "Best fit" }));
  fireEvent.click(body.getByRole("button", { name: "Export" }));
  assert.deepEqual(calls, [["pill", "Car upholstery"], ["sort"], ["export"]]);
});

test("selection_follows_rows: select all ticks exactly the rows on screen", async () => {
  const selected = [];
  const { body, fireEvent } = await draw(vmWith({ selectedIds: [] }), {
    onSelect: (ids) => selected.push(ids),
  });
  fireEvent.click(body.getByRole("checkbox", { name: "Select all prospects" }));
  assert.deepEqual(
    selected.at(-1),
    fixture.rows.map((r) => r.id),
  );
  assert.ok(body.getByText("7 prospects selected"));
});

test("filter chips follow the view model and report a pick", async () => {
  const picked = [];
  const { body, fireEvent, show } = await draw(fixture, {
    onFilter: (f) => picked.push(f),
  });
  const group = body.getByRole("group", { name: "Prospect filter" });
  const chip = (label) =>
    [...group.querySelectorAll("button")].find((b) =>
      text(b).startsWith(label),
    );
  assert.equal(chip("All prospects").getAttribute("aria-pressed"), "true");
  fireEvent.click(chip("Strong fit"));
  assert.deepEqual(picked, ["strong"]);
  assert.equal(chip("Strong fit").getAttribute("aria-pressed"), "true");
  // The server answers with another slice: the chips follow it, not the last click.
  show(vmWith({ filter: "accepted" }));
  assert.equal(chip("Accepted leads").getAttribute("aria-pressed"), "true");
  assert.equal(chip("Strong fit").getAttribute("aria-pressed"), "false");
});

test("page tabs, pause and the widen strip call their handlers with their payloads", async () => {
  const calls = [];
  const { body, fireEvent } = await draw(fixture, {
    onTab: (tab) => calls.push(["tab", tab]),
    onPause: () => calls.push(["pause"]),
    onWiden: (tag) => calls.push(["widen", tag]),
    onNewWithThese: (tags) => calls.push(["new", tags]),
  });
  fireEvent.click(body.getByText("Search and budget"));
  fireEvent.click(body.getByText("Pause"));
  fireEvent.click(body.getByText("Furniture repair"));
  fireEvent.click(body.getByText("New campaign with these"));
  assert.deepEqual(calls, [
    ["tab", "search"],
    ["pause"],
    ["widen", "Furniture repair"],
    ["new", ["Auto trimmers", "Furniture repair", "Curtains and blinds"]],
  ]);
});

test("state_copy: the badge says what the boards say, and the buttons follow the state", async () => {
  let resumed = 0;
  const paused = await draw(vmWith({ state: "paused" }), {
    onResume: () => {
      resumed += 1;
    },
  });
  assert.ok(paused.body.getByText("Search paused"));
  assert.equal(paused.body.queryByText("Pause"), null);
  paused.fireEvent.click(paused.body.getByText("Resume"));
  assert.equal(resumed, 1);
  paused.unmount();
  const complete = await draw(vmWith({ state: "complete" }));
  assert.ok(complete.body.getByText("Search complete"));
  assert.equal(complete.body.queryByText("Pause"), null);
  assert.equal(complete.body.queryByText("Cancel search"), null);
});

test("accessibility: the count is an always-mounted status that holds only the count, and the cancel text is the ruled copy", async () => {
  const { body, fireEvent } = await draw(vmWith({ selectedIds: [] }));
  assert.ok(body.getByRole("columnheader", { name: "Actions" }));
  // Mounted and empty with nothing ticked.
  const status = body.getByRole("status");
  assert.equal(text(status), "");
  fireEvent.click(
    body.getByRole("checkbox", { name: "Select Bravo Upholstery" }),
  );
  fireEvent.click(
    body.getByRole("checkbox", { name: "Select Sizwe Auto Trim" }),
  );
  // The same element, now holding exactly the count: the buttons are outside the live region.
  assert.equal(body.getByRole("status"), status);
  assert.equal(text(status), "2 prospects selected");
  assert.equal(status.querySelector("button"), null);
  fireEvent.click(body.getByText("Cancel search"));
  const dialog = body.getByRole("dialog");
  assert.equal(
    text(dialog.querySelector("p")),
    "Scout finishes the batch it is working on, then stops. The prospects found so far stay here.",
  );
});
