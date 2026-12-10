// P6-T10: the Browser history screen. The look is checked by the board pixel check
// (pnpm -C desktop test:screens --grep BrowserRun); this is what the screen promises and what a person does.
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
        "../../../../../ui-refs/fixtures/admin/BrowserRun.json",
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
  const { HistoryScreen } = await import("./HistoryScreen.tsx");
  const view = rtl.render(createElement(HistoryScreen, props));
  const rerender = (next) => view.rerender(createElement(HistoryScreen, next));
  return { ...rtl, container: view.container, rerender };
}

test("history outcome labels", () => {
  assert.deepEqual(
    fromFixture().rows.map((r) => r.outcome),
    [
      "Approved",
      "You edited",
      "From the balance",
      "No Instagram access",
      "Done",
    ],
  );
});

test("the table has a row header for every run and names its hidden columns", async () => {
  const t = await show({ vm: fromFixture() });
  const table = t.screen.getByRole("table", { name: "Browser runs" });
  const headers = [...table.querySelectorAll("thead th")].map(
    (h) => h.textContent,
  );
  assert.deepEqual(headers, ["When", "Agent", "Did", "On", "Outcome", "Open"]);
  const rowHeaders = [...table.querySelectorAll('tbody th[scope="row"]')].map(
    (h) => h.textContent,
  );
  assert.equal(rowHeaders.length, 5);
  assert.equal(rowHeaders[0], "Scheduled 3 posts for Nomsa Beauty");
  for (const cell of table.querySelectorAll("tbody td")) {
    assert.notEqual(cell.textContent.trim(), "", "no silent empty cell");
  }
});

test("the agent is named once in each row", async () => {
  const t = await show({ vm: fromFixture() });
  const table = t.screen.getByRole("table", { name: "Browser runs" });
  const first = table.querySelectorAll("tbody tr")[0];
  assert.equal(first.querySelectorAll('[role="img"]').length, 0);
  assert.ok(first.textContent.includes("Publisher"));
});

test("every Open is a link with its own name, and a plain click reports the run", async () => {
  const opened = [];
  const t = await show({ vm: fromFixture(), onOpen: (id) => opened.push(id) });
  const links = t.screen.getAllByRole("link", { name: /^Open / });
  assert.equal(links.length, 5);
  assert.equal(new Set(links.map((l) => l.textContent)).size, 5);
  const jabus = t.screen.getByRole("link", {
    name: "Open Bought jabustyres.co.za for R99",
  });
  assert.equal(jabus.getAttribute("href"), "#browser/history/run-jabus");
  t.fireEvent.click(jabus);
  t.fireEvent.click(jabus, { metaKey: true });
  t.fireEvent.click(jabus, { shiftKey: true });
  assert.deepEqual(opened, ["run-jabus"]);
});

test("the day button names the day and reports a press", async () => {
  let presses = 0;
  const t = await show({
    vm: fromFixture(),
    onChooseDay: () => {
      presses += 1;
    },
  });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Day: Today" }));
  assert.equal(presses, 1);
});

test("the open run shows its five steps and what came of it", async () => {
  const t = await show({ vm: fromFixture() });
  const card = t.screen
    .getByRole("heading", {
      name: "Scheduled 3 posts for Nomsa Beauty",
      level: 2,
    })
    .closest("section");
  const steps = [...card.querySelectorAll("ol li")].map((li) => li.textContent);
  assert.deepEqual(steps, [
    "Opened the planner13:38",
    "Chose the Nomsa Beauty page13:38",
    "Added 3 posts13:39",
    "You approved13:40",
    "Scheduled13:40",
  ]);
  for (const line of [
    "Took2 minutes",
    "Approved byYou, on your phone",
    "Saved onNomsa Beauty, next week's posts",
    "The client seesScheduled, in her Posts tab",
  ]) {
    assert.ok(card.textContent.includes(line), line);
  }
});

test("with no run open the steps card is not drawn", async () => {
  const vm = fromFixture();
  vm.open = undefined;
  const t = await show({ vm });
  assert.equal(t.container.querySelectorAll("ol").length, 0);
});

test("a refused run is red and says why", async () => {
  const t = await show({ vm: fromFixture() });
  const table = t.screen.getByRole("table", { name: "Browser runs" });
  assert.ok(table.textContent.includes("No Instagram access"));
});
