// P4-T16: the Revenue Leaving screen. The look is checked by the board pixel check
// (pnpm -C desktop test:screens --grep admin/Leaving); this is what the screen promises and what a person does with it.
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
        "../../../../ui-refs/fixtures/admin/Leaving.json",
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
  const { RevenueLeavingScreen } = await import("./RevenueLeaving.tsx");
  const view = rtl.render(createElement(RevenueLeavingScreen, props));
  const rerender = (next) =>
    view.rerender(createElement(RevenueLeavingScreen, next));
  return { ...rtl, container: view.container, rerender };
}

const tileOf = (container, label) => {
  for (const dl of container.querySelectorAll("dl")) {
    if (dl.querySelector("dt")?.textContent === label) {
      return [...dl.querySelectorAll("dd")].map((dd) => dd.textContent);
    }
  }
  throw new Error(`no tile ${label}`);
};
const rowTexts = (table) =>
  [...table.querySelectorAll("tbody tr")].map((tr) =>
    [...tr.children].map((c) => c.textContent),
  );

test("leaving: the four tiles and the four tabs", async () => {
  const t = await show({ vm: fromFixture() });
  assert.deepEqual(tileOf(t.container, "Cancelling"), ["2", "R1,000 a month"]);
  assert.deepEqual(tileOf(t.container, "Buying their website"), [
    "1",
    "R5,000 once",
  ]);
  assert.deepEqual(tileOf(t.container, "Paused, not paying"), ["3"]);
  assert.deepEqual(tileOf(t.container, "Won back this month"), ["1"]);
  const tabs = t.screen
    .getAllByRole("button")
    .filter((b) => b.hasAttribute("aria-pressed"))
    .map((b) => [b.textContent, b.getAttribute("aria-pressed")]);
  assert.deepEqual(tabs, [
    ["Cancelling2", "true"],
    ["Buying1", "false"],
    ["Paused3", "false"],
    ["Gone6", "false"],
  ]);
});

test("leaving: the rows, the words and the one button on each", async () => {
  const t = await show({ vm: fromFixture() });
  const rows = rowTexts(
    t.screen.getByRole("table", { name: "Clients who are leaving" }),
  );
  assert.deepEqual(rows[0].slice(0, 6), [
    "VCVuka Car Sound",
    "Too expensive",
    "R500",
    "25 Dec",
    "Website comes down",
    "Thabo M.",
  ]);
  assert.match(rows[0][6], /^Win back/);
  assert.equal(rows[1][5], "None");
  assert.match(rows[1][6], /^Open/);
  assert.equal(rows[2][1], "Wants to own it");
  assert.equal(rows[2][4], "Buying for R5,000");
  assert.match(rows[2][6], /^Hand over/);
});

test("hand_over_card: four steps, two done, one waiting for the Designer, one not yet", async () => {
  const t = await show({ vm: fromFixture() });
  const card = t.within(
    t.screen.getByRole("region", { name: "Handing over a bought website" }),
  );
  const items = card.getAllByRole("img");
  assert.deepEqual(
    items.map((i) => i.getAttribute("aria-label")),
    ["Done", "Done", "Not yet", "Not yet"],
  );
  const text = card.getByRole("heading", {
    name: "Handing over a bought website",
  }).parentElement.parentElement.textContent;
  for (const word of [
    "R5,000 paid through PayFast",
    "Website address moved to their name",
    "Website files and logins sent",
    "Waiting for Designer",
    "Monthly payments stopped",
  ]) {
    assert.ok(text.includes(word), word);
  }
  assert.equal(text.split("Waiting for").length - 1, 1);
});

test("with no website being handed over the card is not drawn", async () => {
  const vm = fromFixture();
  vm.handOver = null;
  const t = await show({ vm });
  assert.equal(
    t.screen.queryByRole("region", { name: "Handing over a bought website" }),
    null,
  );
});

test("Win back and Hand over report that row's id once, even when pressed twice", async () => {
  const calls = [];
  let finish;
  const t = await show({
    vm: fromFixture(),
    onWinBack: (id) => {
      calls.push(["win_back", id]);
      return new Promise((resolve) => {
        finish = resolve;
      });
    },
    onHandOver: (id) => calls.push(["hand_over", id]),
  });
  const winBack = t.screen.getByRole("button", {
    name: "Win back Vuka Car Sound",
  });
  t.fireEvent.click(winBack);
  t.fireEvent.click(winBack);
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Hand over Happy Feet Creche" }),
  );
  assert.deepEqual(calls, [
    ["win_back", "leave-1"],
    ["hand_over", "leave-3"],
  ]);
  await t.act(async () => finish());
});

test("a Win back that fails says so under the button", async () => {
  const origError = console.error;
  console.error = () => {};
  try {
    const t = await show({
      vm: fromFixture(),
      onWinBack: async () => {
        throw new Error("no");
      },
    });
    await t.act(async () =>
      t.fireEvent.click(
        t.screen.getByRole("button", { name: "Win back Vuka Car Sound" }),
      ),
    );
    assert.equal(
      (await t.screen.findByRole("alert")).textContent,
      "Could not start the win back. Try again.",
    );
  } finally {
    console.error = origError;
  }
});

test("Open reports a plain click with the row's id and leaves a modified click to the browser", async () => {
  const opened = [];
  const t = await show({ vm: fromFixture(), onOpen: (id) => opened.push(id) });
  const open = t.screen.getByRole("link", { name: "Open Dube Spares" });
  assert.equal(open.getAttribute("href"), "#revenue/leaving/leave-2");
  t.fireEvent.click(open);
  t.fireEvent.click(open, { ctrlKey: true });
  assert.deepEqual(opened, ["leave-2"]);
});

test("a Leaving tab reports itself; the one already on does not; the tab on follows the view model", async () => {
  const tabs = [];
  const t = await show({
    vm: fromFixture(),
    onLeavingTab: (tab) => tabs.push(tab),
  });
  t.fireEvent.click(t.screen.getByRole("button", { name: /^Gone/ }));
  t.fireEvent.click(t.screen.getByRole("button", { name: /^Cancelling/ }));
  assert.deepEqual(tabs, ["gone"]);
  const next = fromFixture();
  next.tab = "paused";
  t.rerender({ vm: next, onLeavingTab: (tab) => tabs.push(tab) });
  assert.equal(
    t.screen
      .getByRole("button", { name: /^Paused/ })
      .getAttribute("aria-pressed"),
    "true",
  );
  assert.equal(
    t.screen
      .getByRole("button", { name: /^Cancelling/ })
      .getAttribute("aria-pressed"),
    "false",
  );
});

test("the header: the cycle, Export and the Revenue tabs work as on Overview", async () => {
  const calls = [];
  const t = await show({
    vm: fromFixture(),
    onChoosePeriod: () => calls.push("period"),
    onExport: () => calls.push("export"),
    onTab: (tab) => calls.push(`tab:${tab}`),
  });
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Cycle: 26 Nov to 25 Dec" }),
  );
  t.fireEvent.click(t.screen.getByRole("button", { name: "Export" }));
  const nav = t.within(
    t.screen.getByRole("navigation", { name: "Revenue pages" }),
  );
  assert.equal(
    nav.getByRole("link", { name: "Leaving" }).getAttribute("aria-current"),
    "page",
  );
  t.fireEvent.click(nav.getByRole("link", { name: "Credits and refunds" }));
  assert.deepEqual(calls, ["period", "export", "tab:credits"]);
});
