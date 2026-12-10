// admin/Payouts (P5-T19): totals from the run, never summed on screen; the approve button through its states (not ready, ready,
// approved, paid); a person with no bank; who may approve; the statement; earlier runs.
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
  JSON.parse(readFileSync(path.join(fixtures, "Payouts.json"), "utf8"));
const flush = async () => {
  const { act } = await import("@testing-library/react");
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
};

async function show(props = {}, vm = fixture()) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { PayoutsScreen } = await import("./Payouts.tsx");
  const make = (v, p) =>
    createElement(PayoutsScreen, { vm: v, ...props, ...p });
  const view = rtl.render(make(vm, {}));
  return { ...rtl, rerender: (v, p = {}) => view.rerender(make(v, p)) };
}

const tile = (_screen, label) =>
  [...document.querySelectorAll("dl.ss-stat-tile")].find(
    (d) => d.querySelector("dt").textContent === label,
  ).textContent;

test("the tiles read the run: R2,200 paying on 31 December, R1,800, R400 and 0", async () => {
  const { screen } = await show();
  assert.ok(tile(screen, "December run").includes("R2,200"));
  assert.ok(tile(screen, "December run").includes("Pays on 31 December"));
  assert.ok(tile(screen, "Commission").includes("R1,800"));
  assert.ok(tile(screen, "Support pay").includes("R400"));
  assert.ok(tile(screen, "Bank details missing").endsWith("0"));
});

test("totals come from run.totalCents and each row's own total, never summed in the renderer", async () => {
  const vm = fixture();
  // A figure that is not the sum of the rows shows as given: the screen adds nothing up.
  vm.run.totalCents = 123400;
  vm.lines[0].totalCents = 77700;
  const { screen } = await show({}, vm);
  assert.ok(tile(screen, "December run").includes("R1,234"));
  const row = screen.getByText("Thabo M.").closest("tr");
  assert.ok(row.textContent.includes("R777"));
  assert.equal(row.textContent.includes("R1,000"), false);
});

test("Thabo M. reads R800, R200, R1,000, Capitec ending 4410 and Ready", async () => {
  const { screen } = await show();
  const cells = [
    ...screen.getByText("Thabo M.").closest("tr").querySelectorAll("td"),
  ].map((td) => td.textContent);
  assert.deepEqual(cells, [
    "TMThabo M.",
    "R800",
    "R200",
    "R1,000",
    "Capitec, ending 4410",
    "Ready",
    "Statement",
  ]);
  assert.ok(screen.getByText("31 December", { selector: "h2" }));
});

test("a person with no bank shows Bank details missing, the count reads 1, and the totals do not move", async () => {
  const vm = fixture();
  vm.lines.push({
    id: "line-nandi",
    name: "Nandi P.",
    initials: "NP",
    commissionCents: 30000,
    supportCents: 0,
    totalCents: 30000,
    bank: null,
    state: "bank_missing",
  });
  vm.run.missingBankCount = 1;
  const { screen } = await show({}, vm);
  const row = screen.getByText("Nandi P.").closest("tr");
  assert.ok(row.textContent.includes("Bank details missing"));
  assert.ok(row.textContent.includes("Not set up"));
  // The tile label and the chip both say it; the tile's number is 1.
  const tileText = [...document.querySelectorAll("dl.ss-stat-tile")]
    .map((d) => d.textContent)
    .find((text) => text.startsWith("Bank details missing"));
  assert.equal(tileText, "Bank details missing1");
  // Her row is outside the run's total: it stays what the server said.
  assert.ok(tile(screen, "December run").includes("R2,200"));
});

test("before the pay date the button is disabled and says Opens on 31 December", async () => {
  const vm = fixture();
  vm.run.state = "not_ready";
  const approved = [];
  const { screen, fireEvent } = await show(
    { onApprove: (id) => approved.push(id) },
    vm,
  );
  const button = screen.getByRole("button", {
    name: "Approve the December run",
  });
  assert.equal(button.getAttribute("aria-disabled"), "true");
  assert.ok(screen.getByText("Opens on 31 December"));
  fireEvent.click(button);
  assert.deepEqual(approved, []);
});

test("Approve the December run approves once however often it is pressed in flight", async () => {
  const approved = [];
  let release;
  const { screen, fireEvent } = await show({
    onApprove: (id) => {
      approved.push(id);
      return new Promise((resolve) => {
        release = resolve;
      });
    },
  });
  const button = screen.getByRole("button", {
    name: "Approve the December run",
  });
  fireEvent.click(button);
  fireEvent.click(button);
  assert.deepEqual(approved, ["run-2026-12"]);
  release();
  await flush();
});

test("a refused approval says so and can be pressed again", async () => {
  let fail = true;
  let calls = 0;
  const { screen, fireEvent } = await show({
    onApprove: () => {
      calls += 1;
      if (fail) throw new Error("no");
    },
  });
  const originalError = console.error;
  console.error = () => {};
  fireEvent.click(
    screen.getByRole("button", { name: "Approve the December run" }),
  );
  await flush();
  console.error = originalError;
  assert.ok(screen.getByText("That did not go through. Try again."));
  fail = false;
  fireEvent.click(
    screen.getByRole("button", { name: "Approve the December run" }),
  );
  await flush();
  assert.equal(calls, 2);
});

test("after approval the button reads Mark as paid and marks the run once", async () => {
  const vm = fixture();
  vm.run.state = "approved";
  const paid = [];
  const approved = [];
  const { screen, fireEvent } = await show(
    { onMarkPaid: (id) => paid.push(id), onApprove: (id) => approved.push(id) },
    vm,
  );
  assert.equal(
    screen.queryByRole("button", { name: "Approve the December run" }),
    null,
  );
  fireEvent.click(screen.getByRole("button", { name: "Mark as paid" }));
  await flush();
  assert.deepEqual(paid, ["run-2026-12"]);
  assert.deepEqual(approved, []);
});

test("a paid run has neither button", async () => {
  const vm = fixture();
  vm.run.state = "paid";
  const { screen } = await show({}, vm);
  assert.equal(screen.queryByRole("button", { name: "Mark as paid" }), null);
  assert.equal(screen.queryByRole("button", { name: /Approve/ }), null);
  assert.ok(screen.getByRole("button", { name: "Export" }));
});

test("Run the day and See money only never see Approve or Mark as paid; Export stays", async () => {
  for (const state of ["not_ready", "ready", "approved"]) {
    const vm = fixture();
    vm.can.approve = false;
    vm.run.state = state;
    const { screen, cleanup } = await show({}, vm);
    assert.equal(
      screen.queryByRole("button", { name: /Approve/ }),
      null,
      state,
    );
    assert.equal(
      screen.queryByRole("button", { name: "Mark as paid" }),
      null,
      state,
    );
    assert.equal(screen.queryByText("Opens on 31 December"), null, state);
    assert.ok(screen.getByRole("button", { name: "Export" }), state);
    cleanup();
  }
});

test("Export reports to the caller", async () => {
  let exported = 0;
  const { screen, fireEvent } = await show({
    onExport: () => {
      exported += 1;
    },
  });
  fireEvent.click(screen.getByRole("button", { name: "Export" }));
  assert.equal(exported, 1);
});

test("Statement opens that person's statement from their own line and Close shuts it", async () => {
  const { screen, fireEvent } = await show();
  fireEvent.click(
    screen.getByText("Lerato K.").closest("tr").querySelector("button"),
  );
  const dialog = screen.getByRole("dialog");
  assert.ok(dialog.textContent.includes("Lerato K."));
  assert.ok(dialog.textContent.includes("December statement"));
  assert.ok(dialog.textContent.includes("R600"));
  assert.ok(dialog.textContent.includes("R800"));
  assert.ok(dialog.textContent.includes("FNB, ending 0921"));
  fireEvent.click(screen.getByRole("button", { name: "Close" }));
  assert.equal(screen.queryByRole("dialog"), null);
});

test("earlier runs show month, people, total and Paid date, and Open reports the run", async () => {
  const opened = [];
  const { screen, fireEvent } = await show({
    onOpenRun: (id) => opened.push(id),
  });
  const row = screen.getByText("November").closest("tr");
  assert.equal(
    [...row.querySelectorAll("td")].map((td) => td.textContent).join("|"),
    "November|3|R1,600|Paid 30 Nov|Open",
  );
  fireEvent.click(
    screen.getByText("October").closest("tr").querySelector("button"),
  );
  assert.deepEqual(opened, ["run-2026-10"]);
});
