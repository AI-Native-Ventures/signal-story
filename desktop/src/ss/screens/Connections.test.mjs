// P1-T15: the behaviour of the Connections screen. The boards themselves are checked pixel for pixel by
// `pnpm -C desktop test:screens --grep Connections`; this file drives the screen in a DOM: the six groups, the badge
// words, which buttons work, and the callbacks with their payloads.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixtureOf = (name) =>
  JSON.parse(
    readFileSync(
      path.resolve(here, `../../../../ui-refs/fixtures/admin/${name}.json`),
      "utf8",
    ),
  );
const full = fixtureOf("Connections");
const later = fixtureOf("ConnectionsLater");

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

let rtl;
let React;
let ConnectionsScreen;
let connectionsVmFromApi;

before(async () => {
  Object.assign(globalThis, {
    document: dom.window.document,
    HTMLElement: dom.window.HTMLElement,
    IS_REACT_ACT_ENVIRONMENT: true,
    window: dom.window,
  });
  rtl = await import("@testing-library/react");
  React = await import("react");
  ({ ConnectionsScreen } = await import("./Connections.tsx"));
  ({ connectionsVmFromApi } = await import("./Connections.vm.ts"));
});

afterEach(() => rtl.cleanup());
after(() => dom.window.close());

const show = (vm, props = {}) =>
  rtl.render(React.createElement(ConnectionsScreen, { vm, ...props }));

const rowOf = (name) => {
  const cell = rtl.screen.getByText(name, { selector: "b" });
  return cell.closest("tr");
};

test("six groups, in board order, hold the fifteen accounts", () => {
  show(full);
  const headings = rtl.screen
    .getAllByRole("heading", { level: 2 })
    .map((h) => h.textContent);
  assert.deepEqual(headings.slice(-6), [
    "Talking to people",
    "Money",
    "Finding businesses",
    "Building and hosting websites",
    "Posting and listings",
    "Keeping watch",
  ]);
  const tables = rtl.screen.getAllByRole("table");
  assert.deepEqual(
    tables.map((t) => t.querySelectorAll("tbody tr").length),
    [2, 1, 2, 6, 2, 2],
  );
});

test("header tiles show the relay's counts, not a recount of the rows", () => {
  show({ ...full, connected: 7, needYou: 2 });
  assert.ok(rtl.screen.getByText("7 of 15"));
  assert.equal(
    rtl.screen.getByText("Need you").closest("dl").textContent,
    "Need you2",
  );
  assert.ok(rtl.screen.getByText("Sealed on the server"));
  assert.ok(rtl.screen.getByText("Agents never see them"));
});

test("the badge words: Connected, Shared with Colony, Balance, By browser", () => {
  show(full);
  const word = (name) =>
    rowOf(name).querySelectorAll("td")[3].textContent.trim();
  assert.equal(word("WhatsApp Business"), "Connected");
  assert.equal(word("PayFast"), "Shared with Colony");
  assert.equal(word("Address registrar"), "Balance R1,240");
  assert.equal(word("Facebook and Instagram"), "By browser");
  assert.equal(word("File storage"), "Connected");
});

test("an account that is not connected says so and its Open does nothing", () => {
  const opened = [];
  show(later, { onOpen: (kind) => opened.push(kind) });
  const row = rowOf("Outscraper");
  assert.equal(
    row.querySelectorAll("td")[3].textContent.trim(),
    "Not connected",
  );
  const button = rtl.within(row).getByRole("button", { name: "Open" });
  assert.equal(button.getAttribute("aria-disabled"), "true");
  rtl.fireEvent.click(button);
  assert.deepEqual(opened, []);
  // A connected account's Open reports its kind.
  rtl.fireEvent.click(
    rtl.within(rowOf("Cloudflare")).getByRole("button", { name: "Open" }),
  );
  assert.deepEqual(opened, ["cloudflare"]);
});

test("later: six connected, nine not, and nine Open buttons are off", () => {
  show(later);
  assert.ok(rtl.screen.getByText("6 of 15"));
  const buttons = rtl.screen.getAllByRole("button", { name: "Open" });
  assert.equal(buttons.length, 15);
  assert.equal(
    buttons.filter((b) => b.getAttribute("aria-disabled") === "true").length,
    9,
  );
});

test("Top up replaces Open for the registrar once it has a balance, and reports its own callback", () => {
  const opened = [];
  const topped = [];
  show(full, {
    onOpen: (kind) => opened.push(kind),
    onTopUp: (kind) => topped.push(kind),
  });
  const row = rowOf("Address registrar");
  assert.equal(rtl.within(row).queryByRole("button", { name: "Open" }), null);
  rtl.fireEvent.click(rtl.within(row).getByRole("button", { name: "Top up" }));
  assert.deepEqual(topped, ["address_registrar"]);
  assert.deepEqual(opened, []);
});

test("needs attention and checking show their own badges and keep Open on", () => {
  const vm = {
    ...full,
    needYou: 1,
    rows: full.rows.map((r) =>
      r.kind === "github"
        ? { ...r, status: "needs_attention" }
        : r.kind === "cloudflare"
          ? { ...r, status: "checking" }
          : r,
    ),
  };
  const opened = [];
  show(vm, { onOpen: (kind) => opened.push(kind) });
  assert.match(rowOf("GitHub").textContent, /Needs attention/);
  assert.match(rowOf("Cloudflare").textContent, /Checking/);
  const button = rtl.within(rowOf("GitHub")).getByRole("button", {
    name: "Open",
  });
  assert.notEqual(button.getAttribute("aria-disabled"), "true");
  rtl.fireEvent.click(button);
  assert.deepEqual(opened, ["github"]);
});

test("the screen follows the view model when it changes", () => {
  const view = show(later);
  assert.ok(rtl.screen.getByText("6 of 15"));
  view.rerender(React.createElement(ConnectionsScreen, { vm: full }));
  assert.ok(rtl.screen.getByText("15 of 15"));
  assert.equal(
    rtl.screen
      .getAllByRole("button", { name: "Open" })
      .filter((b) => b.getAttribute("aria-disabled") === "true").length,
    0,
  );
});

test("the view model is built from the relay's answer: its counts, board order, and a balance only when connected", () => {
  const api = {
    connected: 2,
    needYou: 1,
    total: 15,
    rows: [
      {
        kind: "address_registrar",
        name: "Address registrar",
        group: "building_and_hosting",
        mode: "key",
        status: "healthy",
        usedFor: "Buying .co.za addresses",
        usedBy: "Designer",
        detail: { balanceRand: 1240 },
        secretLast4: "1234",
      },
      {
        kind: "github",
        name: "GitHub",
        group: "building_and_hosting",
        mode: "key",
        status: "not_connected",
        usedFor: "x",
        usedBy: "y",
        detail: { balanceRand: 5 },
      },
      {
        kind: "cloudflare",
        name: "Cloudflare",
        group: "building_and_hosting",
        mode: "key",
        status: "healthy",
        usedFor: "x",
        usedBy: "y",
        detail: { balanceRand: "lots" },
      },
    ],
  };
  const vm = connectionsVmFromApi(api, 5);
  assert.equal(vm.needsCount, 5);
  assert.deepEqual([vm.connected, vm.needYou, vm.total], [2, 1, 15]);
  assert.deepEqual(
    vm.rows.map((r) => [r.kind, r.balanceRand]),
    [
      ["address_registrar", 1240],
      ["github", undefined],
      ["cloudflare", undefined],
    ],
  );
  // Nothing the relay sends beyond the fields the screen uses is carried along.
  assert.equal("secretLast4" in vm.rows[0], false);
  assert.equal("needsCount" in connectionsVmFromApi(api), false);
});
