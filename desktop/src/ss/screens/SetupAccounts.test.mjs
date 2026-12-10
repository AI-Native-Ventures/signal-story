// P4-T13: Setup, Client accounts. The three figures, the columns, the account states as badges (and "Not needed" as plain text),
// and Nudge on every row.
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
  JSON.parse(readFileSync(path.join(fixtures, "ClientAccounts.json"), "utf8"));

async function show(props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { SetupAccountsScreen } = await import("./SetupAccounts.tsx");
  const make = (p) =>
    createElement(SetupAccountsScreen, { vm: fixture(), ...props, ...p });
  const view = rtl.render(make({}));
  return { ...rtl, rerender: (p) => view.rerender(make(p)) };
}

const rowsOf = () =>
  [...document.querySelectorAll("tbody tr")].map((row) =>
    [...row.children].map((c) => c.textContent.trim()),
  );

test("client_accounts: the three figures, Access missing 2 blocks posting", async () => {
  await show();
  const tiles = [...document.querySelectorAll("dl.ss-stat-tile")].map((dl) =>
    [...dl.children].map((c) => c.textContent),
  );
  assert.deepEqual(tiles, [
    ["Clients we post for", "5"],
    ["Access missing", "2", "Blocks posting"],
    ["Google care clients", "1"],
  ]);
});

test("Blocks posting is not drawn when no access is missing", async () => {
  const vm = fixture();
  vm.tiles.accessMissing = 0;
  await show({ vm });
  assert.ok(!document.body.textContent.includes("Blocks posting"));
});

test("columns: Client, Facebook page, Instagram, Google profile, Website address", async () => {
  const t = await show();
  const table = t.screen.getByRole("table", { name: "Client accounts" });
  const headers = [...table.querySelectorAll("thead th")].map((th) =>
    th.textContent.trim(),
  );
  assert.deepEqual(headers.slice(0, 5), [
    "Client",
    "Facebook page",
    "Instagram",
    "Google profile",
    "Website address",
  ]);
});

test("the Khaya Locksmith row: We have it, Missing, Not needed, He must log in", async () => {
  const t = await show();
  const rows = rowsOf();
  assert.deepEqual(rows[2].slice(0, 5), [
    "KLKhaya Locksmith",
    "We have it",
    "Missing",
    "Not needed",
    "He must log in",
  ]);
  assert.deepEqual(rows[0].slice(1, 5), [
    "We have it",
    "We have it",
    "Claiming",
    "We have it",
  ]);
  assert.deepEqual(rows[4].slice(4, 5), ["Waiting for login"]);
  const khaya = t.screen.getByText("Missing");
  assert.equal(khaya.getAttribute("data-tone"), "danger");
  assert.equal(
    t.screen.getAllByText("We have it")[0].getAttribute("data-tone"),
    "success",
  );
  assert.equal(
    t.screen.getByText("Claiming").getAttribute("data-tone"),
    "info",
  );
  assert.equal(
    t.screen.getByText("He must log in").getAttribute("data-tone"),
    "attention",
  );
});

test("Not needed is plain text, not a badge", async () => {
  const t = await show();
  const words = t.screen.getAllByText("Not needed");
  assert.equal(words.length, 6);
  for (const word of words) {
    assert.equal(word.getAttribute("data-tone"), null);
    assert.ok(!word.classList.contains("ss-badge"));
  }
});

test("Nudge reports the row it is on, and a double tap sends once", async () => {
  const log = [];
  let finish = () => {};
  const t = await show({
    onNudge: (id) => {
      log.push(id);
      return new Promise((resolve) => {
        finish = resolve;
      });
    },
  });
  const nudges = t.screen.getAllByRole("button", { name: /^Nudge/ });
  assert.equal(nudges.length, 5);
  t.fireEvent.click(nudges[2]);
  t.fireEvent.click(nudges[2]);
  assert.deepEqual(log, ["c-khaya-locksmith"]);
  await t.act(async () => finish());
  t.fireEvent.click(nudges[4]);
  assert.deepEqual(log, ["c-khaya-locksmith", "c-royal-funeral"]);
});

test("the tab strip has Client accounts current, and the other tabs report", async () => {
  const log = [];
  const t = await show({ onTab: (tab) => log.push(tab) });
  const strip = t.within(
    t.screen.getByRole("navigation", { name: "Setup sections" }),
  );
  assert.equal(
    strip
      .getByRole("link", { name: "Client accounts" })
      .getAttribute("aria-current"),
    "page",
  );
  t.fireEvent.click(strip.getByRole("link", { name: "Going live" }));
  t.fireEvent.click(strip.getByRole("link", { name: "Add-ons" }));
  t.fireEvent.click(strip.getByRole("link", { name: "Client accounts" }));
  assert.deepEqual(log, ["goingLive", "addOns"]);
});
