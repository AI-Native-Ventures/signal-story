// DOM tests for the two Outreach admin screens (admin/Batch = DailyListScreen, admin/StopList = StopListScreen):
// jsdom + @testing-library/react, on the fixtures the pixel check uses. Every interaction the brief names is clicked
// here and the callback payload is checked, so removing the wiring from a screen fails a test.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixture = (name) =>
  JSON.parse(
    readFileSync(
      path.resolve(here, "../../../../ui-refs/fixtures/admin", `${name}.json`),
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
    Node: dom.window.Node,
    IS_REACT_ACT_ENVIRONMENT: true,
    window: dom.window,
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

async function mount(screenFile, exportName, props) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const mod = await import(`./${screenFile}`);
  const Screen = mod[exportName];
  const view = rtl.render(createElement(Screen, props));
  return {
    ...rtl,
    ...view,
    rerenderWith: (next) => view.rerender(createElement(Screen, next)),
  };
}

const calls = () => {
  const log = [];
  const fn = (...args) => log.push(args);
  fn.log = log;
  return fn;
};

const text = (el) => el.textContent.replace(/\s+/g, " ").trim();

// ---------------------------------------------------------------- admin/Batch

test("approve_label_and_gates: the button reads from vm.count and emits the count the admin saw", async () => {
  const vm = fixture("Batch");
  const onApprove = calls();
  const { getByRole } = await mount("DailyList.tsx", "DailyListScreen", {
    vm,
    onApprove,
  });
  const button = getByRole("button", { name: "Approve 30 and send" });
  assert.notEqual(button.getAttribute("aria-disabled"), "true");
  button.click();
  assert.deepEqual(onApprove.log, [[30]]);
});

test("approve_label_and_gates: the label follows the view model when the list changes", async () => {
  const vm = fixture("Batch");
  const onApprove = calls();
  const { getByRole, rerenderWith } = await mount(
    "DailyList.tsx",
    "DailyListScreen",
    { vm, onApprove },
  );
  rerenderWith({ vm: { ...vm, count: 31 }, onApprove });
  getByRole("button", { name: "Approve 31 and send" }).click();
  assert.deepEqual(onApprove.log, [[31]]);
});

test("approve_label_and_gates: disabled and silent when the template is not Approved", async () => {
  for (const status of ["Pending", "Rejected"]) {
    const vm = fixture("Batch");
    vm.template.status = status;
    const onApprove = calls();
    const { getByRole, unmount } = await mount(
      "DailyList.tsx",
      "DailyListScreen",
      { vm, onApprove },
    );
    const button = getByRole("button", { name: "Approve 30 and send" });
    assert.equal(button.getAttribute("aria-disabled"), "true", status);
    button.click();
    assert.deepEqual(onApprove.log, [], status);
    unmount();
  }
});

test("approve_label_and_gates: disabled and silent when the count is 0", async () => {
  const vm = { ...fixture("Batch"), count: 0, rows: [] };
  const onApprove = calls();
  const { getByRole } = await mount("DailyList.tsx", "DailyListScreen", {
    vm,
    onApprove,
  });
  const button = getByRole("button", { name: "Approve 0 and send" });
  assert.equal(button.getAttribute("aria-disabled"), "true");
  button.click();
  assert.deepEqual(onApprove.log, []);
});

test("board_values: the numbers, the message and the rows match the board", async () => {
  const { container, getAllByRole } = await mount(
    "DailyList.tsx",
    "DailyListScreen",
    { vm: fixture("Batch") },
  );
  const page = text(container);
  for (const expected of [
    "Tomorrow's list",
    "Needs your OK",
    "08:00",
    "One every 3 to 6 minutes",
    "Number 1",
    "Signal Story",
    "Costs about",
    "R45",
    "First offer",
    "Checked against the stop list",
  ])
    assert.ok(page.includes(expected), `missing "${expected}"`);
  const rows = getAllByRole("row");
  assert.equal(rows.length, 7, "a header and six businesses");
  assert.match(text(rows[1]), /Sunrise Upholstery.*92.*Strong fit/);
  assert.match(text(rows[5]), /Mama Joy Catering.*81.*Possible fit/);
  assert.ok(text(container).includes("1 to 6 of 30"));
  // The Meta status row reads "Meta status Approved"; the stop list row reads "... Yes".
  assert.match(page, /Meta status\s*Approved/);
  assert.match(page, /Checked against the stop list\s*Yes/);
});

test("hold, sort and the pager call back", async () => {
  const onHold = calls();
  const onSort = calls();
  const onPage = calls();
  const { getByRole } = await mount("DailyList.tsx", "DailyListScreen", {
    vm: fixture("Batch"),
    onHold,
    onSort,
    onPage,
  });
  getByRole("button", { name: "Hold the list" }).click();
  getByRole("button", { name: "Sort: best fit" }).click();
  getByRole("button", { name: "Next" }).click();
  getByRole("button", { name: "Previous" }).click();
  assert.deepEqual(onHold.log, [[]]);
  assert.deepEqual(onSort.log, [[]]);
  assert.deepEqual(onPage.log, [["next"], ["previous"]]);
});

test("remove: the Remove button and the row's tick both hand back that row's business id", async () => {
  const vm = fixture("Batch");
  const onRemove = calls();
  const { getAllByRole, getByRole } = await mount(
    "DailyList.tsx",
    "DailyListScreen",
    { vm, onRemove },
  );
  getAllByRole("button", { name: "Remove" })[2].click();
  getByRole("checkbox", {
    name: "On tomorrow's list: Kopano Glass",
  }).click();
  assert.deepEqual(onRemove.log, [
    ["biz-lindiwe-tailoring"],
    ["biz-kopano-glass"],
  ]);
});

test("remove: after the list changes, only ids still on screen can be handed back", async () => {
  const vm = fixture("Batch");
  const onRemove = calls();
  const { getAllByRole, rerenderWith } = await mount(
    "DailyList.tsx",
    "DailyListScreen",
    { vm, onRemove },
  );
  rerenderWith({
    vm: { ...vm, count: 5, rows: vm.rows.slice(1) },
    onRemove,
  });
  const buttons = getAllByRole("button", { name: "Remove" });
  assert.equal(buttons.length, 5);
  buttons[0].click();
  assert.deepEqual(onRemove.log, [["biz-bongani-re-covers"]]);
});

// ------------------------------------------------------------- admin/StopList

test("stop_numbers_masked: every number reads Ending plus 4 digits and no full number is on the page", async () => {
  const vm = fixture("StopList");
  const { container, getAllByRole } = await mount(
    "StopList.tsx",
    "StopListScreen",
    { vm },
  );
  const rows = getAllByRole("row").slice(1);
  assert.equal(rows.length, 4);
  const endings = rows.map((row) => text(row).match(/Ending \d{4}/)?.[0]);
  assert.deepEqual(endings, [
    "Ending 0144",
    "Ending 2290",
    "Ending 7781",
    "Ending 5102",
  ]);
  // No run of 5 or more digits anywhere on the page.
  assert.doesNotMatch(text(container), /\d{5,}/);
});

test("stop_numbers_masked: the fixture rows carry no field beyond the allowed ones", () => {
  const allowed = [
    "business",
    "campaign",
    "endingDigits",
    "id",
    "said",
    "when",
  ];
  for (const row of fixture("StopList").rows) {
    assert.deepEqual(Object.keys(row).sort(), allowed);
    assert.match(row.endingDigits, /^\d{4}$/);
  }
});

test("board_values: the three figures and the row text match the board", async () => {
  const { getByText, container, getAllByRole } = await mount(
    "StopList.tsx",
    "StopListScreen",
    { vm: fixture("StopList") },
  );
  const figure = (label) => text(getByText(label).closest("dl"));
  assert.equal(figure("On the list"), "On the list37");
  assert.equal(figure("Added this week"), "Added this week4");
  assert.equal(figure("Messages held back by it"), "Messages held back by it2");
  assert.ok(text(container).includes("1 to 4 of 37"));
  assert.match(
    text(getAllByRole("row")[1]),
    /Sbu Spares.*Ending 0144.*Not interested, told Thabo M\..*Monday.*Car services, Tembisa/,
  );
});

test("open, export and the pager call back with their payloads", async () => {
  const onOpen = calls();
  const onExport = calls();
  const onPage = calls();
  const { getAllByRole, getByRole } = await mount(
    "StopList.tsx",
    "StopListScreen",
    { vm: fixture("StopList"), onOpen, onExport, onPage },
  );
  getAllByRole("button", { name: "Open" })[1].click();
  getByRole("button", { name: "Export" }).click();
  getByRole("button", { name: "Next" }).click();
  assert.deepEqual(onOpen.log, [["stop-thulis-salon"]]);
  assert.deepEqual(onExport.log, [[]]);
  assert.deepEqual(onPage.log, [["next"]]);
});

test("add a number: the dialog hands back the typed number and words, and starts empty each time", async () => {
  const onAdd = calls();
  const { getByRole, getByLabelText, queryByRole, fireEvent } = await mount(
    "StopList.tsx",
    "StopListScreen",
    { vm: fixture("StopList"), onAdd },
  );
  assert.equal(queryByRole("dialog"), null);

  fireEvent.click(getByRole("button", { name: "Add a number" }));
  fireEvent.change(getByLabelText("Phone number"), {
    target: { value: " 0710000144 " },
  });
  fireEvent.change(getByLabelText("What they said"), {
    target: { value: "Stop" },
  });
  fireEvent.click(getByRole("button", { name: "Add to the stop list" }));
  assert.deepEqual(onAdd.log, [["0710000144", "Stop"]]);
  assert.equal(queryByRole("dialog"), null);

  // Reopened: nothing left over from last time.
  fireEvent.click(getByRole("button", { name: "Add a number" }));
  assert.equal(getByLabelText("Phone number").value, "");
  assert.equal(getByLabelText("What they said").value, "");
  // An empty number is not added.
  fireEvent.click(getByRole("button", { name: "Add to the stop list" }));
  assert.equal(onAdd.log.length, 1);
  // Cancel adds nothing.
  fireEvent.change(getByLabelText("Phone number"), {
    target: { value: "0710000999" },
  });
  fireEvent.click(getByRole("button", { name: "Cancel" }));
  assert.equal(onAdd.log.length, 1);
  assert.equal(queryByRole("dialog"), null);
});
