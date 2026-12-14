// entrepreneur/Statements: December is still to pay out with its day, the paid months name the bank and the last
// 4 only, the download button reports its month, and no account number is anywhere in the view model or the screen.
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, installDom, recorder } from "../../tests/unit/dom.ts";
import { StatementsScreen } from "./Statements.tsx";
import type { StatementsVm } from "./Statements.vm.ts";

installDom();
const vm = fixture<StatementsVm>("Statements");

test("the months, their states and their amounts follow the view model", async () => {
  const { body } = await draw(StatementsScreen, { vm });
  assert.ok(body.getByText("R2,200 earned since October."));
  assert.ok(body.getByText("December"));
  assert.ok(body.getByText("Pays out 31 December"));
  assert.ok(body.getByText("So far"));
  assert.ok(body.getByText("November"));
  assert.equal(body.getAllByText("Paid to Capitec, ending 4410").length, 2);
  assert.ok(body.getByText("October"));
  assert.ok(body.getByText("R1,000"));
  assert.ok(body.getByText("R800"));
  assert.ok(body.getByText("R400"));
  assert.equal(body.getAllByText("Paid").length, 2);
});

test("the view model holds no account number, only the last 4", async () => {
  assert.equal(JSON.stringify(vm).includes("accountNumber"), false);
  const { body } = await draw(StatementsScreen, { vm });
  assert.equal(/accountNumber/i.test(document.body.textContent ?? ""), false);
  assert.equal(body.getAllByText("Paid to Capitec, ending 4410").length, 2);
});

test("each download button reports its own month, named for screen readers", async () => {
  const downloaded: string[] = [];
  const { body, fireEvent } = await draw(StatementsScreen, {
    vm,
    onDownload: (id) => downloaded.push(id),
  });
  fireEvent.click(
    body.getByRole("button", { name: "Download the November statement" }),
  );
  fireEvent.click(
    body.getByRole("button", { name: "Download the December statement" }),
  );
  assert.deepEqual(downloaded, ["2026-11", "2026-12"]);
});

test("the back arrow goes to earnings", async () => {
  const { paths, onNavigate } = recorder();
  const { fireEvent } = await draw(StatementsScreen, { vm, onNavigate });
  const back = Array.from(document.querySelectorAll("a")).find(
    (a) => a.getAttribute("href") === "/earnings" && !a.textContent,
  );
  assert.ok(back);
  fireEvent.click(back as HTMLElement);
  assert.deepEqual(paths, ["/earnings"]);
});
