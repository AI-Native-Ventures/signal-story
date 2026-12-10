// P6-T11: the Browser sites screen. The look is checked by the board pixel check
// (pnpm -C desktop test:screens --grep BrowserSites); this is what the screen promises and what a person does.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";
import { parseApprovals } from "./SitesScreen.vm.ts";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});
const readJson = (name) =>
  JSON.parse(
    readFileSync(
      fileURLToPath(
        new URL(
          `../../../../../ui-refs/fixtures/admin/${name}.json`,
          import.meta.url,
        ),
      ),
      "utf8",
    ),
  );
const fixture = readJson("BrowserSites");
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
  const { SitesScreen } = await import("./SitesScreen.tsx");
  const view = rtl.render(createElement(SitesScreen, props));
  const rerender = (next) => view.rerender(createElement(SitesScreen, next));
  return { ...rtl, container: view.container, rerender };
}

test("sites as drawn", () => {
  const vm = fromFixture();
  assert.deepEqual(
    vm.signedIn.map((s) => [s.label, s.hourly]),
    [
      ["Meta Business Suite", 20],
      ["Google Business Profile", 10],
      ["Address registrar", 5],
    ],
  );
  assert.deepEqual(
    vm.noSignIn.map((s) => s.hourly),
    [60, 60, null],
  );
  assert.equal(vm.clientPages.facebookPages, 5);
  assert.deepEqual(vm.clientPages.instagram, { have: 3, of: 4 });
  assert.equal(vm.clientPages.passwordsHeld, "none");
  assert.equal(vm.earnTrust.afterApprovals, 20);
});

test("the approvals field takes a whole number from 1 to 999", () => {
  assert.equal(parseApprovals("20"), 20);
  assert.equal(parseApprovals(" 7 "), 7);
  assert.equal(parseApprovals("999"), 999);
  for (const bad of ["", "0", "1000", "2.5", "x", "-3", "1e2"]) {
    assert.equal(parseApprovals(bad), undefined, bad);
  }
});

test("both tables have row headers, a column heading each and no silent empty cell; no limit is said in words", async () => {
  const t = await show({ vm: fromFixture() });
  for (const name of ["Signed in on this computer", "No sign-in needed"]) {
    const table = t.screen.getByRole("table", { name });
    assert.equal(table.querySelectorAll('tbody th[scope="row"]').length, 3);
    for (const cell of table.querySelectorAll("tbody td")) {
      assert.notEqual(cell.textContent.trim(), "", `${name}: empty cell`);
    }
  }
  const second = t.screen.getByRole("table", { name: "No sign-in needed" });
  const hourly = [...second.querySelectorAll("tbody tr")].map(
    (r) => r.lastElementChild.textContent,
  );
  assert.deepEqual(hourly, ["60", "60", "No limit"]);
});

test("each Open is a link named for its site; a plain click reports the site, a modified click does not", async () => {
  const opened = [];
  const t = await show({
    vm: fromFixture(),
    onOpenSite: (id) => opened.push(id),
  });
  const links = t.screen.getAllByRole("link", { name: /^Open / });
  assert.equal(links.length, 3);
  const registrar = t.screen.getByRole("link", {
    name: "Open Address registrar",
  });
  assert.equal(registrar.getAttribute("href"), "#browser/sites/registrar");
  t.fireEvent.click(registrar);
  t.fireEvent.click(registrar, { ctrlKey: true });
  assert.deepEqual(opened, ["registrar"]);
});

test("Add a site, See each client and Sign out each report once", async () => {
  const calls = [];
  const t = await show({
    vm: fromFixture(),
    onAddSite: () => calls.push("add"),
    onSeeClients: () => calls.push("clients"),
    onSignOutAll: () => calls.push("signout"),
  });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Add a site" }));
  const see = t.screen.getByRole("link", { name: "See each client" });
  t.fireEvent.click(see);
  t.fireEvent.click(see, { metaKey: true });
  t.fireEvent.click(t.screen.getByRole("button", { name: "Sign out" }));
  assert.deepEqual(calls, ["add", "clients", "signout"]);
});

test("the trust field sends a valid number when the person is done, shows an error for a bad one and sends nothing for it", async () => {
  const patches = [];
  const t = await show({ vm: fromFixture(), onChange: (p) => patches.push(p) });
  const field = () =>
    t.screen.getByRole("textbox", {
      name: "Approvals with no change before it stops asking",
    });
  t.fireEvent.change(field(), { target: { value: "25" } });
  assert.deepEqual(patches, [], "nothing is sent while typing");
  t.fireEvent.blur(field());
  assert.deepEqual(patches, [{ earnTrust: { afterApprovals: 25 } }]);
  t.fireEvent.change(field(), { target: { value: "x" } });
  t.fireEvent.blur(field());
  assert.deepEqual(patches.length, 1);
  assert.equal(field().getAttribute("aria-invalid"), "true");
  const message = document.getElementById(
    field().getAttribute("aria-describedby"),
  );
  assert.equal(message.textContent, "Use a whole number from 1 to 999");
  t.fireEvent.change(field(), { target: { value: "0" } });
  t.fireEvent.keyDown(field(), { key: "Enter" });
  assert.equal(patches.length, 1);
});

test("trust: 2 on the way to 20 is never sent, and going back to a value compares with the last one sent", async () => {
  const patches = [];
  const t = await show({ vm: fromFixture(), onChange: (p) => patches.push(p) });
  const field = () =>
    t.screen.getByRole("textbox", {
      name: "Approvals with no change before it stops asking",
    });
  // 20 is what the view model holds. Typing "2" then "20" is no change and sends nothing at all.
  t.fireEvent.change(field(), { target: { value: "2" } });
  t.fireEvent.change(field(), { target: { value: "20" } });
  t.fireEvent.blur(field());
  assert.deepEqual(patches, []);
  // 2 is sent when the person is done with it; then 20 again is a change from the 2 last sent, though the view model has not
  // caught up.
  t.fireEvent.change(field(), { target: { value: "2" } });
  t.fireEvent.keyDown(field(), { key: "Enter" });
  t.fireEvent.change(field(), { target: { value: "20" } });
  t.fireEvent.blur(field());
  assert.deepEqual(patches, [
    { earnTrust: { afterApprovals: 2 } },
    { earnTrust: { afterApprovals: 20 } },
  ]);
});

test("the typed number is not clobbered by an equal rebuild or a change meanwhile, and follows the view model when nothing is being typed", async () => {
  const t = await show({ vm: fromFixture() });
  const field = () =>
    t.screen.getByRole("textbox", {
      name: "Approvals with no change before it stops asking",
    });
  t.fireEvent.change(field(), { target: { value: "30" } });
  t.rerender({ vm: fromFixture() });
  assert.equal(field().value, "30");
  const next = fromFixture();
  next.earnTrust.afterApprovals = 40;
  t.rerender({ vm: next });
  assert.equal(field().value, "30", "an edit in progress is not overwritten");
  t.fireEvent.keyDown(field(), { key: "Escape" });
  assert.equal(field().value, "40");
  const later = fromFixture();
  later.earnTrust.afterApprovals = 50;
  t.rerender({ vm: later });
  assert.equal(field().value, "50");
});

test("Only for is a named group of two pills; picking the other reports the scope, pressing the picked one reports nothing", async () => {
  const patches = [];
  const t = await show({ vm: fromFixture(), onChange: (p) => patches.push(p) });
  const group = t.screen.getByRole("group", { name: "Only for" });
  const pills = [...group.querySelectorAll("button")];
  assert.deepEqual(
    pills.map((p) => [p.textContent, p.getAttribute("aria-pressed")]),
    [
      ["Scheduling posts", "true"],
      ["Anything on that site", "false"],
    ],
  );
  t.fireEvent.click(pills[0]);
  assert.deepEqual(patches, []);
  t.fireEvent.click(pills[1]);
  assert.deepEqual(patches, [{ earnTrust: { scope: "anything" } }]);
  assert.equal(
    t.screen
      .getByRole("button", { name: "Anything on that site" })
      .getAttribute("aria-pressed"),
    "true",
  );
});

test("One mistake takes it back reports the value it asks for", async () => {
  const patches = [];
  const t = await show({ vm: fromFixture(), onChange: (p) => patches.push(p) });
  const sw = t.screen.getByRole("switch", {
    name: "One mistake takes it back",
  });
  assert.equal(sw.getAttribute("aria-checked"), "true");
  t.fireEvent.click(sw);
  assert.deepEqual(patches, [{ earnTrust: { oneMistakeTakesItBack: false } }]);
});

test("the nav shows the count of people needed", async () => {
  const t = await show({ vm: fromFixture() });
  assert.ok(t.screen.getByRole("link", { name: "Needs a person, 5" }));
});

test("trust: Escape gives back the last value sent and sends nothing, and the server cannot overwrite typing", async () => {
  const patches = [];
  const t = await show({ vm: fromFixture(), onChange: (p) => patches.push(p) });
  const field = () =>
    t.screen.getByRole("textbox", {
      name: "Approvals with no change before it stops asking",
    });
  t.fireEvent.change(field(), { target: { value: "12" } });
  const next = fromFixture();
  next.earnTrust.afterApprovals = 21;
  t.rerender({ vm: next, onChange: (p) => patches.push(p) });
  assert.equal(field().value, "12");
  t.fireEvent.keyDown(field(), { key: "Escape" });
  assert.equal(field().value, "21");
  t.fireEvent.blur(field());
  assert.deepEqual(patches, []);
});
