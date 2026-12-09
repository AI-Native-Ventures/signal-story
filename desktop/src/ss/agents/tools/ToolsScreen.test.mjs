// P6-T08: the Tools grid. Read only: 14 tools by 7 agents, drawn from the view model, with nothing to press.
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
  "../../../../../ui-refs/fixtures/admin",
);
const fromFixture = (name) =>
  JSON.parse(readFileSync(path.join(fixtures, `${name}.json`), "utf8"));

async function show(vm = fromFixture("AgentTools")) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { ToolsScreen } = await import("./ToolsScreen.tsx");
  rtl.render(createElement(ToolsScreen, { vm }));
  return rtl;
}

test("tools grid is 14 rows by 7 agents", () => {
  const vm = fromFixture("AgentTools");
  assert.equal(vm.rows.length, 14);
  for (const row of vm.rows) assert.equal(row.cells.length, 7);
  assert.equal(vm.agents.length, 7);
});

test("the screen draws every tool and every agent column", async () => {
  const t = await show();
  const table = t.screen.getByRole("table", {
    name: "Which agent may use which tool",
  });
  const rows = t.within(table).getAllByRole("row");
  // header row with the pictures, then the 14 tools (the names row under the pictures is hidden from the tree)
  assert.equal(rows.length, 15);
  assert.equal(t.within(table).getAllByRole("columnheader").length, 8);
  for (const row of fromFixture("AgentTools").rows) {
    assert.ok(t.within(table).getByText(row.label), row.label);
  }
});

test("ticks and Asks you sit under the right agent", async () => {
  const t = await show();
  const table = t.screen.getByRole("table", {
    name: "Which agent may use which tool",
  });
  const cellOf = (tool, agentIndex) =>
    t
      .within(t.within(table).getByText(tool).closest("tr"))
      .getAllByRole("cell")[agentIndex];
  // Search Google Maps: Scout only
  assert.equal(
    t.within(cellOf("Search Google Maps", 0)).getAllByRole("img").length,
    1,
  );
  assert.equal(
    t.within(cellOf("Search Google Maps", 1)).queryAllByRole("img").length,
    0,
  );
  // Send a WhatsApp offer: Messenger asks
  assert.ok(t.within(cellOf("Send a WhatsApp offer", 1)).getByText("Asks you"));
  // Use the browser: Success and Publisher ask
  assert.ok(t.within(cellOf("Use the browser", 4)).getByText("Asks you"));
  assert.ok(t.within(cellOf("Use the browser", 5)).getByText("Asks you"));
  assert.equal(t.within(table).getAllByText("Asks you").length, 4);
});

test("a changed view model changes the grid, and nothing on it can be pressed", async () => {
  const vm = fromFixture("AgentTools");
  vm.rows[0].cells = ["no", "no", "no", "no", "no", "no", "yes"];
  const t = await show(vm);
  const table = t.screen.getByRole("table", {
    name: "Which agent may use which tool",
  });
  const first = t.within(table).getByText("Search Google Maps").closest("tr");
  const cells = t.within(first).getAllByRole("cell");
  assert.equal(t.within(cells[0]).queryAllByRole("img").length, 0);
  assert.equal(t.within(cells[6]).getAllByRole("img").length, 1);
  assert.equal(t.within(table).queryAllByRole("button").length, 0);
  assert.equal(t.within(table).queryAllByRole("switch").length, 0);
  assert.equal(t.within(table).queryAllByRole("link").length, 0);
});

test("each tool is a row header, so a tick is read with its tool", async () => {
  const t = await show();
  const table = t.screen.getByRole("table", {
    name: "Which agent may use which tool",
  });
  const heads = t.within(table).getAllByRole("rowheader");
  assert.deepEqual(
    heads.map((h) => h.textContent),
    fromFixture("AgentTools").rows.map((r) => r.label),
  );
  assert.equal(heads[0].getAttribute("scope"), "row");
});

test("a tool an agent may not use says so to a screen reader", async () => {
  const t = await show();
  const vm = fromFixture("AgentTools");
  const no = vm.rows.flatMap((r) => r.cells).filter((c) => c === "no").length;
  assert.ok(no > 0);
  assert.equal(t.screen.getAllByText("Cannot use it").length, no);
  // the first row: Scout may, the other six may not
  const first = t.screen.getByText("Search Google Maps").closest("tr");
  const cells = t.within(first).getAllByRole("cell");
  assert.equal(
    t.within(cells[1]).getByText("Cannot use it").textContent,
    "Cannot use it",
  );
});

test("each agent name is read once: the picture names the column, the name under it is for the eye", async () => {
  const t = await show();
  const table = t.screen.getByRole("table", {
    name: "Which agent may use which tool",
  });
  for (const name of ["Scout", "Messenger"]) {
    assert.equal(t.within(table).getAllByRole("img", { name }).length, 1);
    assert.equal(
      t.within(table).getAllByRole("columnheader", { name }).length,
      1,
    );
    const drawn = t.within(table).getByText(name);
    assert.ok(drawn.closest('[aria-hidden="true"]'), name);
  }
});

test("the names row is hidden from the accessibility tree: no blank row, no extra row header", async () => {
  const t = await show();
  const table = t.screen.getByRole("table", {
    name: "Which agent may use which tool",
  });
  const namesRow = t.within(table).getByText("Scout").closest("tr");
  assert.equal(namesRow.parentElement.tagName, "TBODY");
  assert.equal(namesRow.getAttribute("aria-hidden"), "true");
  // the header row and the 14 tools; the names row is not among them
  const rows = t.within(table).getAllByRole("row");
  assert.equal(rows.length, 15);
  assert.ok(!rows.includes(namesRow));
  assert.equal(t.within(table).getAllByRole("rowheader").length, 14);
});
