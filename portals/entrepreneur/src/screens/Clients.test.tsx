// entrepreneur/Clients (and ClientsEmpty): what a picture cannot check. Rows come from the view model, an unopenable row is
// not a link, the tabs and the links report what was picked, and a new view model replaces the old one on screen.
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, recorder, installDom } from "../../tests/unit/dom.ts";
import { ClientsScreen } from "./Clients.tsx";
import { formatRand } from "./formatRand.ts";
import type { ClientsVm } from "./Clients.vm.ts";

installDom();
const vm = fixture<ClientsVm>("Clients");
const empty = fixture<ClientsVm>("ClientsEmpty");

test("formatRand writes whole rand without cents, otherwise two digits", () => {
  assert.equal(formatRand(80000), "R800");
  assert.equal(formatRand(2667), "R26.67");
  assert.equal(formatRand(2607), "R26.07", "single digit cents are padded");
  assert.equal(formatRand(105000), "R1,050");
  assert.equal(formatRand(0), "R0");
  assert.equal(formatRand(100000), "R1,000");
  assert.equal(
    formatRand(123456789),
    "R1,234,567.89",
    "large grouped amount with cents",
  );
  assert.equal(formatRand(-2607), "-R26.07");
  assert.throws(() => formatRand(10.5), /whole cents/);
});

/** The row element a piece of text sits in: walk up from the text until the ancestor holds every string. */
function rowHolding(
  body: { getByText: (text: string) => Element },
  startText: string,
  mustHold: string[],
): Element {
  let el: Element | null = body.getByText(startText);
  for (let depth = 0; depth < 6 && el !== null; depth += 1) {
    if (mustHold.every((s) => el?.textContent?.includes(s))) return el;
    el = el.parentElement;
  }
  throw new Error(`no row holding ${mustHold.join(", ")} under ${startText}`);
}

test("each row shows the name, its note and this month's amount from the view model", async () => {
  const { body } = await draw(ClientsScreen, { vm });
  assert.ok(body.getByText("Nomsa Beauty"));
  assert.ok(body.getByText("R800"));
  assert.ok(body.getByText("Brought her in, 30%. You look after her."));
  assert.ok(body.getByText("6 more"));
});

test("a paused client reads Paused, not paying at R0, in her own row", async () => {
  const { body } = await draw(ClientsScreen, { vm });
  const row = rowHolding(body, "Vuka Car Sound", ["Paused, not paying", "R0"]);
  assert.ok(row.textContent?.includes("Vuka Car Sound"));
  assert.equal(body.getAllByText("R0").length, 1, "only the paused row is R0");
});

test("the 6 more row carries the grouped clients' share and their amount", async () => {
  const { body } = await draw(ClientsScreen, { vm });
  // The more row in the fixture groups 6 clients at the payment share (10%) totalling R50 this month.
  const row = rowHolding(body, "6 more", [
    "6 more",
    "Got the payment, 10%",
    "R50",
  ]);
  assert.ok(row.textContent?.includes("6 more"));
});

test("only rows that can open are links, and they go to the client page", async () => {
  const { paths, onNavigate } = recorder();
  const { body, fireEvent } = await draw(ClientsScreen, { vm, onNavigate });
  assert.equal(
    body.queryByRole("link", { name: /Tembisa Glass/ }),
    null,
    "nothing to show yet, so plain text",
  );
  assert.equal(body.queryByRole("link", { name: /Vuka Car Sound/ }), null);
  fireEvent.click(body.getByRole("link", { name: /Nomsa Beauty/ }));
  assert.deepEqual(paths, ["/clients/nomsa-beauty"]);
});

test("the tabs report the tab picked, each with its count", async () => {
  const picked: string[] = [];
  const { body, fireEvent } = await draw(ClientsScreen, {
    vm,
    onTab: (tab) => picked.push(tab),
  });
  const care = body.getByRole("radio", { name: /I look after 2/ });
  fireEvent.click(care);
  assert.deepEqual(picked, ["care"]);
  assert.ok(body.getByRole("radio", { name: /I earn from 10/ }));
});

test("Bring in a business links to /link", async () => {
  const { paths, onNavigate } = recorder();
  const { body, fireEvent } = await draw(ClientsScreen, { vm, onNavigate });
  fireEvent.click(body.getByRole("link", { name: /Bring in a business/ }));
  assert.deepEqual(paths, ["/link"]);
});

test("the empty state replaces the list and its button goes to the calls", async () => {
  const { paths, onNavigate } = recorder();
  const { body, fireEvent } = await draw(ClientsScreen, {
    vm: empty,
    onNavigate,
  });
  assert.equal(body.queryByRole("link", { name: /Nomsa/ }), null);
  assert.equal(
    body.queryByRole("link", { name: /Bring in a business/ }),
    null,
    "the footer button is for a full list",
  );
  const action = body.getByRole("link", { name: "Go to my calls" });
  assert.ok(action, "the empty state has a call to action");
  fireEvent.click(action);
  assert.deepEqual(paths, ["/calls"]);
});

test("a new view model replaces what is on screen: no row of the old one stays", async () => {
  const { body, show } = await draw(ClientsScreen, { vm });
  show({ vm: { ...vm, rows: vm.rows.slice(1, 2) } });
  assert.equal(body.queryByText("Nomsa Beauty"), null);
  assert.ok(body.getByText("Mzansi Braai Spot"));
});
