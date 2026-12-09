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
  assert.deepEqual(onHold.log, [[]]);
  assert.deepEqual(onSort.log, [[]]);
  assert.deepEqual(onPage.log, [["next"]]);
});

test("pager: Previous on the first page and Next on the last page do nothing, the middle pages do both", async () => {
  for (const [name, page, expected] of [
    ["first page", { from: 1, to: 6, total: 30 }, [["next"]]],
    ["middle page", { from: 7, to: 12, total: 30 }, [["previous"], ["next"]]],
    ["last page", { from: 25, to: 30, total: 30 }, [["previous"]]],
    ["only page", { from: 1, to: 4, total: 4 }, []],
  ]) {
    for (const [screen, exportName, file] of [
      ["Batch", "DailyListScreen", "DailyList.tsx"],
      ["StopList", "StopListScreen", "StopList.tsx"],
    ]) {
      const onPage = calls();
      const view = await mount(file, exportName, {
        vm: { ...fixture(screen), page },
        onPage,
      });
      view.getByRole("button", { name: "Previous" }).click();
      view.getByRole("button", { name: "Next" }).click();
      assert.deepEqual(onPage.log, expected, `${screen}, ${name}`);
      view.unmount();
    }
  }
});

test("template status: an unknown status shows as a neutral badge with its own words, does not throw and does not let the list go", async () => {
  const vm = fixture("Batch");
  vm.template.status = "Paused";
  const onApprove = calls();
  const { getByRole, container } = await mount(
    "DailyList.tsx",
    "DailyListScreen",
    { vm, onApprove },
  );
  assert.match(text(container), /Meta status\s*Paused/);
  const button = getByRole("button", { name: "Approve 30 and send" });
  assert.equal(button.getAttribute("aria-disabled"), "true");
  button.click();
  assert.deepEqual(onApprove.log, []);
});

test("remove: the Remove button hands back that row's business id, and it is the only way to drop a business", async () => {
  const vm = fixture("Batch");
  const onRemove = calls();
  const { getAllByRole, getByRole, queryAllByRole } = await mount(
    "DailyList.tsx",
    "DailyListScreen",
    { vm, onRemove },
  );
  getAllByRole("button", { name: "Remove" })[2].click();
  assert.deepEqual(onRemove.log, [["biz-lindiwe-tailoring"]]);
  // The row's tick is a picture as the board draws it: no control, and clicking it does nothing.
  assert.equal(queryAllByRole("checkbox").length, 0);
  const tick = getByRole("img", { name: "On tomorrow's list: Kopano Glass" });
  tick.click();
  assert.equal(onRemove.log.length, 1);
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

test("stop_numbers_masked: a full-length number in endingDigits still shows at most 4 digits", async () => {
  const vm = fixture("StopList");
  vm.rows[0].endingDigits = "+27 71 000 0144";
  vm.rows[1].endingDigits = "0710002290";
  vm.rows[2].endingDigits = "77";
  const { container, getAllByRole } = await mount(
    "StopList.tsx",
    "StopListScreen",
    { vm },
  );
  const rows = getAllByRole("row").slice(1);
  assert.match(text(rows[0]), /Ending 0144(?!\d)/);
  assert.match(text(rows[1]), /Ending 2290(?!\d)/);
  assert.match(text(rows[2]), /Ending 77(?!\d)/);
  const page = container.innerHTML;
  assert.ok(!page.includes("0710002290"), "no full number in the DOM");
  assert.ok(!page.includes("000 0144"), "no longer tail in the DOM");
  assert.ok(!/\d{5,}/.test(text(container)), "no run of 5 digits on the page");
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

/** Presses a button by name inside act, so the async work it starts (onAdd, state updates) settles before we look. */
const press = (view, name) =>
  view.act(async () => {
    view.fireEvent.click(view.getByRole("button", { name }));
  });

/** Opens the Add dialog, types a number and words, and presses Add. */
async function fillAndAdd(view, number, said) {
  await press(view, "Add a number");
  view.fireEvent.change(view.getByLabelText("Phone number"), {
    target: { value: number },
  });
  view.fireEvent.change(view.getByLabelText("What they said"), {
    target: { value: said },
  });
  await press(view, "Add to the stop list");
}

test("add a number: on success the number and words reach onAdd trimmed, the dialog closes and starts empty next time", async () => {
  const onAdd = calls();
  const view = await mount("StopList.tsx", "StopListScreen", {
    vm: fixture("StopList"),
    onAdd,
  });
  const { getByLabelText, queryByRole } = view;
  assert.equal(queryByRole("dialog"), null);

  await fillAndAdd(view, " 0710000144 ", " Stop ");
  assert.deepEqual(onAdd.log, [["0710000144", "Stop"]]);
  assert.equal(queryByRole("dialog"), null);

  // Reopened: nothing left over from last time.
  await press(view, "Add a number");
  assert.equal(getByLabelText("Phone number").value, "");
  assert.equal(getByLabelText("What they said").value, "");
  // An empty number is not added.
  await press(view, "Add to the stop list");
  assert.equal(onAdd.log.length, 1);
  // Cancel adds nothing.
  view.fireEvent.change(getByLabelText("Phone number"), {
    target: { value: "0710000999" },
  });
  await press(view, "Cancel");
  assert.equal(onAdd.log.length, 1);
  assert.equal(queryByRole("dialog"), null);
});

test("add a number: when onAdd rejects or throws the dialog stays open with the typed values and an error", async () => {
  for (const failure of [
    () => Promise.reject(new Error("422 bad number")),
    () => {
      throw new Error("offline");
    },
  ]) {
    const calledWith = [];
    const onAdd = (...args) => {
      calledWith.push(args);
      return failure();
    };
    const view = await mount("StopList.tsx", "StopListScreen", {
      vm: fixture("StopList"),
      onAdd,
    });
    const { getByLabelText, queryByRole, getByRole, unmount } = view;
    await fillAndAdd(view, "0710000144", "Stop");
    assert.match(text(getByRole("alert")), /was not added to the stop list/);
    assert.ok(queryByRole("dialog"), "the dialog is still open");
    assert.equal(getByLabelText("Phone number").value, "0710000144");
    assert.equal(getByLabelText("What they said").value, "Stop");
    assert.equal(calledWith.length, 1);
    // The admin can try again.
    await press(view, "Add to the stop list");
    assert.equal(calledWith.length, 2);
    unmount();
  }
});

test("add a number: a failure then a success closes the dialog, clears the error and the typed number", async () => {
  let attempt = 0;
  const onAdd = async () => {
    attempt += 1;
    if (attempt === 1) throw new Error("offline");
  };
  const view = await mount("StopList.tsx", "StopListScreen", {
    vm: fixture("StopList"),
    onAdd,
  });
  const { getByLabelText, queryByRole } = view;
  await fillAndAdd(view, "0710000144", "Stop");
  assert.ok(queryByRole("alert"));
  await press(view, "Add to the stop list");
  assert.equal(queryByRole("dialog"), null);
  await press(view, "Add a number");
  assert.equal(getByLabelText("Phone number").value, "");
  assert.equal(queryByRole("alert"), null);
});

test("add a number: while the add is in flight a second press does not send it twice and the dialog stays open", async () => {
  let release = () => {};
  const gate = new Promise((resolve) => {
    release = resolve;
  });
  const calledWith = [];
  const onAdd = (...args) => {
    calledWith.push(args);
    return gate;
  };
  const view = await mount("StopList.tsx", "StopListScreen", {
    vm: fixture("StopList"),
    onAdd,
  });
  const { queryByRole } = view;
  await fillAndAdd(view, "0710000144", "Stop");
  await press(view, "Add to the stop list");
  assert.equal(calledWith.length, 1);
  assert.ok(queryByRole("dialog"), "still open until it resolves");
  await view.act(async () => release());
  assert.equal(queryByRole("dialog"), null);
});

test("export: the Export button shows only when the view model says canExport", async () => {
  const shown = await mount("StopList.tsx", "StopListScreen", {
    vm: fixture("StopList"),
  });
  assert.ok(shown.queryByRole("button", { name: "Export" }));
  shown.unmount();
  const hidden = await mount("StopList.tsx", "StopListScreen", {
    vm: { ...fixture("StopList"), canExport: false },
  });
  assert.ok(!hidden.queryByRole("button", { name: "Export" }), "Export hidden");
  assert.ok(hidden.queryByRole("button", { name: "Add a number" }));
});
