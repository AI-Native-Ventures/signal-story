// admin/Commission (P5-T18): the tiles, the open query and its timeline, the answers (once each, with what they send), the
// table and its Change dialog, and a person who may only read.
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
  JSON.parse(readFileSync(path.join(fixtures, "Commission.json"), "utf8"));
const flush = async () => {
  const { act } = await import("@testing-library/react");
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 0));
  });
};

async function show(props = {}, vm = fixture()) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { CommissionScreen } = await import("./Commission.tsx");
  const view = rtl.render(createElement(CommissionScreen, { vm, ...props }));
  return { ...rtl, view };
}

test("the four tiles read 22, R1,800, 1 Needs you and 0", async () => {
  const { screen } = await show();
  const tile = (label) => screen.getByText(label).closest("dl");
  assert.equal(
    tile("Clients with commission").textContent.includes("22"),
    true,
  );
  assert.ok(tile("Commission this month").textContent.includes("R1,800"));
  const queries = tile("Queries open").textContent;
  assert.ok(queries.includes("1") && queries.includes("Needs you"));
  assert.ok(tile("Changed by you this month").textContent.endsWith("0"));
});

test("the timeline reads Offer sent 30 Nov, Thabo called 2 Dec, 4 min, Owner said yes 20 min after his call, On record now Signal Story", async () => {
  const { screen } = await show();
  const facts = [
    ...document.querySelectorAll("dl.ss-fact-rows dt, dl.ss-fact-rows dd"),
  ].map((el) => el.textContent);
  assert.deepEqual(facts, [
    "Offer sent",
    "30 Nov",
    "Thabo called",
    "2 Dec, 4 min",
    "Owner said yes",
    "20 min after his call",
    "On record now",
    "Signal Story",
  ]);
  assert.ok(screen.getByText("1 day"));
});

test("the Kasi Coals row reads Signal Story three times, None, 0% and R0", async () => {
  const { screen } = await show();
  const cells = [
    ...screen.getByText("Kasi Coals").closest("tr").querySelectorAll("td"),
  ].map((td) => td.textContent);
  assert.deepEqual(cells.slice(1), [
    "Signal Story",
    "Signal Story",
    "Signal Story",
    "None",
    "0%",
    "R0",
    "Change",
  ]);
});

test("a row where steps are held draws ticks and the share and earnings as given", async () => {
  const { screen } = await show();
  const row = screen.getByText("Mzansi Braai Spot").closest("tr");
  assert.equal(row.querySelectorAll('[role="img"]').length, 2);
  assert.ok(row.textContent.includes("20%"));
  assert.ok(row.textContent.includes("R100"));
});

test("a share that is not whole cents or whole percent is shown as the server worked it out", async () => {
  const vm = fixture();
  vm.rows[0].earnsCents = 2667;
  vm.rows[0].shareBps = 2500;
  const { screen } = await show({}, vm);
  const row = screen.getByText("Nomsa Beauty").closest("tr");
  assert.ok(row.textContent.includes("R26.67"));
  assert.ok(row.textContent.includes("25%"));
});

test("Give him the step asks once, with the step and who gets it, and shows the new share", async () => {
  const given = [];
  let release;
  const { screen, fireEvent } = await show({
    onGiveStep: (give) => {
      given.push(give);
      return new Promise((resolve) => {
        release = resolve;
      });
    },
  });
  // The new share is said with the button: 20% and R100 a month.
  assert.ok(screen.getByText("He would earn 20% on Jozi Glass: R100 a month."));
  const button = screen.getByRole("button", { name: "Give him the step" });
  fireEvent.click(button);
  fireEvent.click(button);
  assert.deepEqual(given, [
    { queryId: "query-1", step: "got_yes", to: "thabo" },
  ]);
  // The other two answers wait while one is in flight.
  fireEvent.click(screen.getByRole("button", { name: "Keep it as it is" }));
  assert.equal(given.length, 1);
  release();
  await flush();
});

test("Keep it as it is and Ask him a question each report the query", async () => {
  const seen = [];
  const { screen, fireEvent } = await show({
    onKeepAsItIs: (id) => seen.push(["keep", id]),
    onAskQuestion: (id) => seen.push(["ask", id]),
  });
  fireEvent.click(screen.getByRole("button", { name: "Keep it as it is" }));
  await flush();
  fireEvent.click(screen.getByRole("button", { name: "Ask him a question" }));
  await flush();
  assert.deepEqual(seen, [
    ["keep", "query-1"],
    ["ask", "query-1"],
  ]);
});

test("a refused answer says so and can be pressed again", async () => {
  let fail = true;
  let calls = 0;
  const { screen, fireEvent } = await show({
    onKeepAsItIs: () => {
      calls += 1;
      if (fail) throw new Error("no");
    },
  });
  const originalError = console.error;
  console.error = () => {};
  fireEvent.click(screen.getByRole("button", { name: "Keep it as it is" }));
  await flush();
  console.error = originalError;
  assert.ok(screen.getByText("That did not go through. Try again."));
  fail = false;
  fireEvent.click(screen.getByRole("button", { name: "Keep it as it is" }));
  await flush();
  assert.equal(calls, 2);
  assert.equal(screen.queryByText("That did not go through. Try again."), null);
});

test("without ChangePricesCommission there is no Change and no query button, and the query still reads", async () => {
  const vm = fixture();
  vm.can.changePrices = false;
  const { screen } = await show({}, vm);
  assert.equal(screen.queryByRole("button", { name: "Change" }), null);
  assert.equal(
    screen.queryByRole("button", { name: "Give him the step" }),
    null,
  );
  assert.equal(
    screen.queryByRole("button", { name: "Keep it as it is" }),
    null,
  );
  assert.equal(
    screen.queryByRole("button", { name: "Ask him a question" }),
    null,
  );
  assert.equal(document.querySelectorAll("thead th").length, 7);
  assert.ok(
    screen.getByText(
      "I got the yes from Jozi Glass on my call on 2 December. I only have the payment step.",
    ),
  );
  assert.ok(screen.getByText("Who won each step"));
});

test("with no open query the card is gone", async () => {
  const vm = fixture();
  vm.query = null;
  vm.tiles.queriesOpen = 0;
  const { screen } = await show({}, vm);
  assert.equal(screen.queryByText("Query"), null);
  assert.equal(screen.queryByText("Needs you"), null);
});

test("Change opens the dialog for that client, starting from who holds each step", async () => {
  const { screen, fireEvent } = await show();
  const row = screen.getByText("Mzansi Braai Spot").closest("tr");
  fireEvent.click(row.querySelector("button"));
  const dialog = screen.getByRole("dialog");
  assert.ok(dialog.textContent.includes("Mzansi Braai Spot"));
  const pressed = (step) =>
    [...dialog.querySelectorAll("fieldset")]
      .find((f) => f.querySelector("legend").textContent === step)
      .querySelector('[aria-pressed="true"]').textContent;
  assert.equal(pressed("Brought it in"), "Signal Story");
  assert.equal(pressed("Got the yes"), "Thabo M.");
  assert.equal(pressed("Got the payment"), "Thabo M.");
  // Nothing changed yet: Save change waits.
  assert.equal(
    screen
      .getByRole("button", { name: "Save change" })
      .getAttribute("aria-disabled"),
    "true",
  );
});

test("Save change sends only the step that changed, once, and the dialog closes", async () => {
  const saved = [];
  const { screen, fireEvent } = await show({
    onChangeSteps: (c) => {
      saved.push(c);
    },
  });
  fireEvent.click(
    screen
      .getByText("Jozi Glass", { selector: "span" })
      .closest("tr")
      .querySelector("button"),
  );
  const dialog = screen.getByRole("dialog");
  const group = (step) =>
    [...dialog.querySelectorAll("fieldset")].find(
      (f) => f.querySelector("legend").textContent === step,
    );
  fireEvent.click(
    [...group("Got the yes").querySelectorAll("button")].find(
      (b) => b.textContent === "Thabo M.",
    ),
  );
  const save = screen.getByRole("button", { name: "Save change" });
  fireEvent.click(save);
  fireEvent.click(save);
  await flush();
  assert.deepEqual(saved, [
    { rowId: "row-jozi", holders: { got_yes: "thabo" } },
  ]);
  assert.equal(screen.queryByRole("dialog"), null);
});

const splitVm = () => {
  const vm = fixture();
  const row = vm.rows.find((r) => r.id === "row-mzansi");
  // Lerato brought the client in, Thabo got the yes and the payment: one row, two holders.
  row.holders = {
    brought_in: "lerato",
    got_yes: "thabo",
    got_payment: "thabo",
  };
  row.steps = { brought_in: true, got_yes: true, got_payment: true };
  return vm;
};
const openChange = (screen, fireEvent, client) => {
  fireEvent.click(
    screen.getByText(client).closest("tr").querySelector("button"),
  );
  const dialog = screen.getByRole("dialog");
  const group = (step) =>
    [...dialog.querySelectorAll("fieldset")].find(
      (f) => f.querySelector("legend").textContent === step,
    );
  const pressed = (step) =>
    group(step).querySelector('[aria-pressed="true"]').textContent;
  const pill = (step, name) =>
    [...group(step).querySelectorAll("button")].find(
      (b) => b.textContent === name,
    );
  return { dialog, pressed, pill };
};

test("a split row opens with each step on its own holder, and saving one step sends only that step", async () => {
  const saved = [];
  const { screen, fireEvent } = await show(
    {
      onChangeSteps: (c) => {
        saved.push(c);
      },
    },
    splitVm(),
  );
  const { pressed, pill } = openChange(screen, fireEvent, "Mzansi Braai Spot");
  assert.equal(pressed("Brought it in"), "Lerato K.");
  assert.equal(pressed("Got the yes"), "Thabo M.");
  assert.equal(pressed("Got the payment"), "Thabo M.");
  fireEvent.click(pill("Got the payment", "Signal Story"));
  fireEvent.click(screen.getByRole("button", { name: "Save change" }));
  await flush();
  assert.deepEqual(saved, [
    { rowId: "row-mzansi", holders: { got_payment: "signal_story" } },
  ]);
});

test("a holder who is not on the list shows as a selected pill that cannot be picked, and is never sent unless changed away", async () => {
  const saved = [];
  const vm = splitVm();
  const row = vm.rows.find((r) => r.id === "row-mzansi");
  row.holders.brought_in = "nandi";
  row.holderNames = { nandi: "Nandi P." };
  const { screen, fireEvent } = await show(
    {
      onChangeSteps: (c) => {
        saved.push(c);
      },
    },
    vm,
  );
  const { pressed, pill } = openChange(screen, fireEvent, "Mzansi Braai Spot");
  assert.equal(pressed("Brought it in"), "Nandi P.");
  assert.equal(
    pill("Brought it in", "Nandi P.").getAttribute("aria-disabled"),
    "true",
  );
  fireEvent.click(pill("Got the yes", "Lerato K."));
  fireEvent.click(screen.getByRole("button", { name: "Save change" }));
  await flush();
  assert.deepEqual(saved, [
    { rowId: "row-mzansi", holders: { got_yes: "lerato" } },
  ]);
});

test("a refused save keeps the dialog open and says so; Cancel closes it without sending", async () => {
  const saved = [];
  const { screen, fireEvent } = await show({
    onChangeSteps: (c) => {
      saved.push(c);
      throw new Error("no");
    },
  });
  fireEvent.click(
    screen.getByText("Kasi Coals").closest("tr").querySelector("button"),
  );
  const dialog = screen.getByRole("dialog");
  const pill = [...dialog.querySelectorAll("button")].find(
    (b) => b.textContent === "Lerato K.",
  );
  fireEvent.click(pill);
  const originalError = console.error;
  console.error = () => {};
  fireEvent.click(screen.getByRole("button", { name: "Save change" }));
  await flush();
  console.error = originalError;
  assert.equal(saved.length, 1);
  assert.ok(screen.getByRole("dialog"));
  assert.ok(screen.getByText("That did not go through. Try again."));
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  assert.equal(screen.queryByRole("dialog"), null);
  assert.equal(saved.length, 1);
});

test("the entrepreneur filter and the pager report to the caller", async () => {
  const seen = [];
  const { screen, fireEvent } = await show({
    onPickEntrepreneur: () => seen.push("pick"),
    onPage: (d) => seen.push(d),
  });
  fireEvent.click(screen.getByRole("button", { name: /All entrepreneurs/ }));
  fireEvent.click(screen.getByRole("button", { name: "Next" }));
  fireEvent.click(screen.getByRole("button", { name: "Previous" }));
  // Previous on the first page does nothing.
  assert.deepEqual(seen, ["pick", "next"]);
  assert.ok(screen.getByText("1 to 6 of 42"));
});
