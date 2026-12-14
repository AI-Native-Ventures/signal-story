// entrepreneur/Earn and EarnEmpty: the tiles and rows come straight from the server's cents, the pay day is the
// server's date, the four actions go where the board sends them, and the empty month shows R0 with the first
// client prompt instead of the actions and list.
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, installDom, recorder } from "../../tests/unit/dom.ts";
import { EarnScreen, payDateText } from "./Earn.tsx";
import type { EarnVm } from "./Earn.vm.ts";

installDom();
const vm = fixture<EarnVm>("Earn");
const empty = fixture<EarnVm>("EarnEmpty");

test("the card and tiles show the server's cents as written", async () => {
  const { body } = await draw(EarnScreen, { vm });
  assert.ok(body.getByText("Earned in December"));
  assert.ok(body.getByText("R1,000"));
  assert.ok(body.getByText("THABO MOKOENA"));
  assert.ok(body.getByText("Commission"));
  assert.ok(body.getByText("R800"));
  assert.ok(body.getByText("Support pay"));
  assert.ok(body.getByText("R200"));
  // The tiles are not just present: commission (then its figure) comes before support pay (then its figure)
  // in the drawn order, so swapping the tiles fails here and not only in the pixel check.
  const drawn = document.body.textContent ?? "";
  const at = (text: string) => drawn.indexOf(text);
  assert.ok(at("Commission") < at("R800"), "commission tile first");
  assert.ok(
    at("R800") < at("Support pay"),
    "commission figure before support tile",
  );
  assert.ok(at("Support pay") < at("R200"), "support figure under its tile");
  assert.equal(payDateText("2026-12-31"), "31 DEC");
});

test("this month's rows show each line's caption and what it earned, with a plus", async () => {
  const { body } = await draw(EarnScreen, { vm });
  assert.ok(body.getByText("THIS MONTH"));
  assert.ok(body.getByText("30% of R2,000"));
  assert.ok(body.getByText("Looking after her"));
  assert.ok(body.getByText("20% of R500"));
  assert.ok(body.getByText("8 more clients"));
  assert.ok(body.getByText("10% each"));
  assert.ok(body.getByText("+R600"));
  assert.equal(body.getAllByText("+R200").length, 1);
  assert.equal(body.getAllByText("+R100").length, 2);
});

test("the four actions go to the client list, statements, the bank and the link", async () => {
  const { paths, onNavigate } = recorder();
  const { body, fireEvent } = await draw(EarnScreen, { vm, onNavigate });
  fireEvent.click(body.getByRole("link", { name: /By client/ }));
  fireEvent.click(body.getByRole("link", { name: /Statements/ }));
  fireEvent.click(body.getByRole("link", { name: /My bank/ }));
  fireEvent.click(body.getByRole("link", { name: /Earn more/ }));
  assert.deepEqual(paths, [
    "/clients",
    "/earnings/statements",
    "/earnings/bank",
    "/link",
  ]);
});

test("the empty month shows R0 everywhere and the first client prompt, with no actions or list", async () => {
  const { paths, onNavigate } = recorder();
  const { body, fireEvent } = await draw(EarnScreen, { vm: empty, onNavigate });
  assert.equal(body.getAllByText("R0").length, 3, "card and both tiles");
  assert.ok(body.getByText("Your first client starts this"));
  assert.ok(body.getByText("10% a month for each step you win."));
  assert.equal(body.queryByText("THIS MONTH"), null);
  assert.equal(body.queryByRole("link", { name: /By client/ }), null);
  fireEvent.click(body.getByRole("link", { name: "Go to my calls" }));
  assert.deepEqual(paths, ["/calls"]);
});

test("a new view model replaces the rows on screen", async () => {
  const { body, show } = await draw(EarnScreen, { vm });
  show({ vm: { ...vm, rows: vm.rows.slice(0, 1), totalCents: 60000 } });
  assert.ok(body.getByText("R600"));
  assert.equal(body.queryByText("Mzansi Braai Spot"), null);
});
