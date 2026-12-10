// P4-T13: Setup, Add-ons. The three figures, the rows with their steps and who has the next move, and the Nudge and Open buttons.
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
  JSON.parse(readFileSync(path.join(fixtures, "Setups.json"), "utf8"));

async function show(props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { SetupAddOnsScreen } = await import("./SetupAddOns.tsx");
  const make = (p) =>
    createElement(SetupAddOnsScreen, { vm: fixture(), ...props, ...p });
  return rtl.render(make({})) && rtl;
}

const rowsOf = () =>
  [...document.querySelectorAll("tbody tr")].map((row) =>
    [...row.children].map((c) => c.textContent.trim()),
  );

test("add_ons: the three figures", async () => {
  await show();
  const tiles = [...document.querySelectorAll("dl.ss-stat-tile")].map((dl) =>
    [...dl.children].map((c) => c.textContent),
  );
  assert.deepEqual(tiles, [
    ["Being set up", "4"],
    ["Waiting for the client", "2"],
    ["Running", "7"],
  ]);
});

test("add_ons rows: Khaya Locksmith waits on the client with Nudge, Nomsa Beauty is Thabo M. introduced with Open", async () => {
  const t = await show();
  const rows = rowsOf();
  assert.equal(rows.length, 4);
  assert.deepEqual(rows[0], [
    "KLKhaya Locksmith",
    "We post for you",
    "Instagram access missing",
    "Client",
    "2 days",
    "Nudge Khaya Locksmith",
  ]);
  assert.deepEqual(rows[3], [
    "NBNomsa Beauty",
    "A person for support",
    "Thabo M. introduced",
    "Thabo M.",
    "5 Dec",
    "Open Nomsa Beauty",
  ]);
  assert.deepEqual(
    rows.map((r) => r[1]),
    [
      "We post for you",
      "Menu and WhatsApp orders",
      "Google care",
      "A person for support",
    ],
  );
  assert.deepEqual(
    rows.map((r) => r[2]),
    [
      "Instagram access missing",
      "Waiting for her menu",
      "Claiming his Google profile",
      "Thabo M. introduced",
    ],
  );
  const tone = (word) => t.screen.getByText(word).getAttribute("data-tone");
  assert.equal(tone("Instagram access missing"), "danger");
  assert.equal(tone("Waiting for her menu"), "attention");
  assert.equal(tone("Claiming his Google profile"), "info");
  assert.equal(tone("Thabo M. introduced"), "success");
});

test("Nudge and Open report their own row, and a double tap on Nudge sends once", async () => {
  const log = [];
  let finish = () => {};
  const t = await show({
    onOpen: (id) => log.push(["open", id]),
    onNudge: (id) => {
      log.push(["nudge", id]);
      return new Promise((resolve) => {
        finish = resolve;
      });
    },
  });
  t.fireEvent.click(
    t.screen.getByRole("button", { name: "Open Sbu's Car Wash" }),
  );
  const nudge = t.screen.getByRole("button", {
    name: "Nudge Mama Thandi's Kitchen",
  });
  t.fireEvent.click(nudge);
  t.fireEvent.click(nudge);
  assert.deepEqual(log, [
    ["open", "a-sbu-google-care"],
    ["nudge", "a-mama-thandi-menu"],
  ]);
  await t.act(async () => finish());
  assert.equal(nudge.getAttribute("aria-busy"), null);
});

test("the tab strip has Add-ons current, and the other tabs report", async () => {
  const log = [];
  const t = await show({ onTab: (tab) => log.push(tab) });
  const strip = t.within(
    t.screen.getByRole("navigation", { name: "Setup sections" }),
  );
  assert.equal(
    strip.getByRole("link", { name: "Add-ons" }).getAttribute("aria-current"),
    "page",
  );
  t.fireEvent.click(strip.getByRole("link", { name: "Going live" }));
  t.fireEvent.click(strip.getByRole("link", { name: "Add-ons" }));
  t.fireEvent.click(strip.getByRole("link", { name: "Client accounts" }));
  assert.deepEqual(log, ["goingLive", "accounts"]);
});
