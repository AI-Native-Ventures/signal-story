// P5-T16: the Support page and its change dialog. The figures, the rows and the room as drawn, the money gone for someone who
// runs the day, and Change: a warning line first for a client with an open question, one pick, one post, nothing carried over.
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
const fromFixture = (name) =>
  JSON.parse(readFileSync(path.join(fixtures, `${name}.json`), "utf8"));

async function show(props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { SupportScreen } = await import("./Support.tsx");
  const make = (p) =>
    createElement(SupportScreen, {
      vm: fromFixture("Support"),
      ...props,
      ...p,
    });
  const view = rtl.render(make({}));
  return { ...rtl, rerender: (p) => view.rerender(make(p)) };
}

test("the figures as drawn", async () => {
  const t = await show();
  const text = document.body.textContent;
  for (const word of [
    "Clients paying for a person",
    "2",
    "R1,000 a month",
    "We pay out",
    "R400",
    "R200 a client",
    "Open questions",
    "Slowest answer today",
    "3 hours",
  ]) {
    assert.ok(text.includes(word), word);
  }
  assert.equal(t.screen.getAllByRole("term").length, 4);
});

test("Who looks after whom: a row for each client, with the person, the day, the questions and how fast they answer", async () => {
  const t = await show();
  const table = t.screen.getByRole("table", { name: "Who looks after whom" });
  const rows = t.within(table).getAllByRole("row").slice(1);
  assert.deepEqual(
    rows.map((r) => r.textContent.replace(/^[A-Z]{2}/, "")),
    [
      "Nomsa BeautyThabo M.5 Dec13 hoursChange Nomsa Beauty",
      "Royal Funeral ServicesLerato K.20 Nov040 minChange Royal Funeral Services",
    ],
  );
});

test("Room to take more: Thabo 1 of 5, Lerato 1 of 5, Sipho 0 of 5", async () => {
  const t = await show();
  const card = t.screen.getByRole("region", { name: "Room to take more" });
  for (const word of ["Thabo M.1 of 5", "Lerato K.1 of 5", "Sipho N.0 of 5"]) {
    assert.ok(card.textContent.includes(word), word);
  }
  const away = t.screen.getByRole("region", { name: "Away or leaving" });
  for (const word of [
    "Clients go toAnother person",
    "The cover earnsDays with work only",
    "Nobody freeSuccess answers",
  ]) {
    assert.ok(away.textContent.includes(word), word);
  }
});

test("someone who runs the day: no money in the figures, and the We pay out tile is gone", async () => {
  const vm = fromFixture("Support");
  vm.money = null;
  const t = await show({ vm });
  assert.deepEqual(
    t.screen.getAllByRole("term").map((x) => x.textContent),
    ["Clients paying for a person", "Open questions", "Slowest answer today"],
  );
  assert.ok(
    !/R\s?\d/.test(document.body.textContent),
    document.body.textContent,
  );
});

test("the frame: Support is the open tab and another tab reports", async () => {
  const log = [];
  const t = await show({ onTab: (tab) => log.push(tab) });
  const tabs = t.screen.getByRole("navigation", {
    name: "Entrepreneurs pages",
  });
  const links = t.within(tabs).getAllByRole("link");
  assert.equal(links[5].getAttribute("aria-current"), "page");
  t.fireEvent.click(links[0]);
  assert.deepEqual(log, ["people"]);
});

test("Change on a client with an open question shows the warning line first, above the people", async () => {
  const t = await show();
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Change Nomsa Beauty" }),
  );
  const dialog = t.screen.getByRole("dialog", {
    name: "Change who looks after Nomsa Beauty",
  });
  const text = dialog.textContent;
  assert.ok(
    text.includes("Nomsa Beauty has a question that is not answered yet."),
  );
  assert.ok(text.indexOf("has a question") < text.indexOf("Lerato K."));
  // A client with no open question gets none.
  t.fireEvent.click(t.within(dialog).getByRole("button", { name: "Cancel" }));
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Change Royal Funeral Services" }),
  );
  const second = t.screen.getByRole("dialog", {
    name: "Change who looks after Royal Funeral Services",
  });
  assert.ok(!second.textContent.includes("not answered yet"));
});

test("the dialog lists everyone but the person already looking after the client; Change waits for a pick, posts once with both ids, then closes", async () => {
  const posts = [];
  let finish;
  const t = await show({
    onChangePerson: (clientId, personId) => {
      posts.push([clientId, personId]);
      return new Promise((resolve) => {
        finish = resolve;
      });
    },
  });
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Change Nomsa Beauty" }),
  );
  const dialog = t.screen.getByRole("dialog");
  const group = t
    .within(dialog)
    .getByRole("radiogroup", { name: "Who looks after Nomsa Beauty" });
  const radios = t.within(group).getAllByRole("radio");
  assert.deepEqual(
    radios.map((r) => r.getAttribute("aria-checked")),
    ["false", "false"],
  );
  assert.deepEqual(
    t
      .within(group)
      .getAllByRole("radio")
      .map((r) => r.closest("span").textContent),
    ["Lerato K.1 of 5", "Sipho N.0 of 5"],
  );
  const change = t.within(dialog).getByRole("button", { name: "Change" });
  assert.equal(change.getAttribute("aria-disabled"), "true");
  t.fireEvent.click(change);
  assert.deepEqual(posts, []);
  t.fireEvent.click(t.within(group).getByRole("radio", { name: /Sipho N\./ }));
  assert.equal(
    t
      .within(group)
      .getByRole("radio", { name: /Sipho N\./ })
      .getAttribute("aria-checked"),
    "true",
  );
  // Picking another moves the pick.
  t.fireEvent.click(t.within(group).getByRole("radio", { name: /Lerato K\./ }));
  assert.equal(
    t
      .within(group)
      .getByRole("radio", { name: /Sipho N\./ })
      .getAttribute("aria-checked"),
    "false",
  );
  t.fireEvent.click(t.within(group).getByRole("radio", { name: /Sipho N\./ }));
  t.fireEvent.click(change);
  t.fireEvent.click(change);
  assert.deepEqual(posts, [["support-1", "sipho"]]);
  assert.equal(change.getAttribute("aria-busy"), "true");
  await t.act(async () => {
    finish();
  });
  assert.equal(t.screen.queryByRole("dialog"), null);
});

test("a pick never carries over to the next client, and Cancel posts nothing", async () => {
  const posts = [];
  const t = await show({
    onChangePerson: (...args) => {
      posts.push(args);
    },
  });
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Change Nomsa Beauty" }),
  );
  t.fireEvent.click(t.screen.getByRole("radio", { name: /Sipho N\./ }));
  t.fireEvent.click(
    t
      .within(t.screen.getByRole("dialog"))
      .getByRole("button", { name: "Cancel" }),
  );
  assert.equal(t.screen.queryByRole("dialog"), null);
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Change Royal Funeral Services" }),
  );
  const radios = t.screen.getAllByRole("radio");
  // Thabo and Sipho are the choices for Lerato's client: nothing is picked.
  assert.deepEqual(
    radios.map((r) => r.getAttribute("aria-checked")),
    ["false", "false"],
  );
  assert.equal(
    t
      .within(t.screen.getByRole("dialog"))
      .getByRole("button", { name: "Change" })
      .getAttribute("aria-disabled"),
    "true",
  );
  assert.deepEqual(posts, []);
});

test("a person with no room is shown but cannot be picked", async () => {
  const vm = fromFixture("Support");
  vm.room[2] = { id: "sipho", name: "Sipho N.", taking: 5, max: 5 };
  const posts = [];
  const t = await show({
    vm,
    onChangePerson: (...args) => {
      posts.push(args);
    },
  });
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Change Nomsa Beauty" }),
  );
  const full = t.screen.getByRole("radio", { name: /Sipho N\./ });
  assert.equal(full.getAttribute("aria-disabled"), "true");
  assert.ok(t.screen.getByRole("dialog").textContent.includes("No room"));
  t.fireEvent.click(full);
  assert.equal(full.getAttribute("aria-checked"), "false");
  const change = t
    .within(t.screen.getByRole("dialog"))
    .getByRole("button", { name: "Change" });
  t.fireEvent.click(change);
  assert.deepEqual(posts, []);
});

test("a refused change keeps the dialog open and says so", async () => {
  const error = console.error;
  console.error = () => {};
  try {
    const t = await show({
      onChangePerson: async () => {
        throw new Error("no");
      },
    });
    t.fireEvent.click(
      t.screen.getByRole("button", { name: "Change Nomsa Beauty" }),
    );
    t.fireEvent.click(t.screen.getByRole("radio", { name: /Sipho N\./ }));
    t.fireEvent.click(
      t
        .within(t.screen.getByRole("dialog"))
        .getByRole("button", { name: "Change" }),
    );
    await t.act(async () => {});
    assert.ok(
      t.screen
        .getByRole("dialog")
        .textContent.includes("The change was not made. Try again."),
    );
  } finally {
    console.error = error;
  }
});
