// entrepreneur/AddBiz: an existing business shows the note with its share, a stop listed number is refused with no
// reason and cannot be added, and Add posts the three fields as typed.
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, installDom } from "../../tests/unit/dom.ts";
import { AddBizScreen } from "./AddBiz.tsx";
import { type AddBizSend, type AddBizVm, canAddBusiness } from "./AddBiz.vm.ts";

installDom();
const vm = fixture<AddBizVm>("AddBiz");
const add = "Add to my calls";

test("an existing number shows the note and its up-to share, and she can still add", async () => {
  const sent: AddBizSend[] = [];
  const { body, fireEvent } = await draw(AddBizScreen, {
    vm,
    onAdd: (b) => sent.push(b),
  });
  assert.ok(body.getByText("We already have this business"));
  assert.ok(
    body.getByText(
      "You can still earn the steps you win from here: up to 20%.",
    ),
  );
  fireEvent.click(body.getByRole("button", { name: add }));
  assert.deepEqual(sent, [
    { name: "Bheki Auto Electric", number: "071 555 0152", area: "Tembisa" },
  ]);
});

test("a stop listed number shows only that it cannot be added, never why, and Add will not act", async () => {
  assert.equal(
    canAddBusiness(
      { name: "X", number: "071 555 0152", area: "Tembisa" },
      { state: "stopped", checkedNumber: "071 555 0152" },
    ),
    false,
  );
  // An answer about a different number than the one typed decides nothing: it must not stop, or pass, this number.
  assert.equal(
    canAddBusiness(
      { name: "X", number: "082 555 0190", area: "Tembisa" },
      { state: "free", checkedNumber: "071 555 0152" },
    ),
    false,
    "the checked-free answer was for another number",
  );
  assert.equal(
    canAddBusiness(
      { name: "X", number: "082 555 0190", area: "Tembisa" },
      { state: "free", checkedNumber: "082 555 0190" },
    ),
    true,
  );
  const sent: AddBizSend[] = [];
  const { body, fireEvent } = await draw(AddBizScreen, {
    vm: {
      ...vm,
      lookup: { state: "stopped", checkedNumber: "071 555 0152" },
    },
    onAdd: (b) => sent.push(b),
  });
  assert.ok(body.getByText("We cannot add this business"));
  assert.equal(body.queryByText(/stop list|blocked|refused because/i), null);
  const button = body.getByRole("button", { name: add });
  assert.equal(button.getAttribute("aria-disabled"), "true");
  fireEvent.click(button);
  assert.deepEqual(sent, []);
});

test("leaving the number field asks the server about that number, and empty fields cannot be added", async () => {
  const checked: string[] = [];
  const { body, fireEvent } = await draw(AddBizScreen, {
    vm: {
      ...vm,
      name: "",
      number: "",
      area: "",
      lookup: { state: "free", checkedNumber: "" },
    },
    onCheckNumber: (number) => checked.push(number),
  });
  fireEvent.change(body.getByLabelText("Owner's WhatsApp number"), {
    target: { value: "082 555 0190" },
  });
  fireEvent.focusOut(body.getByLabelText("Owner's WhatsApp number"));
  assert.deepEqual(checked, ["082 555 0190"]);
  assert.equal(
    body.getByRole("button", { name: add }).getAttribute("aria-disabled"),
    "true",
  );
});

test("editing the number after a check clears the answer: Add will not act until that number is checked", async () => {
  const sent: AddBizSend[] = [];
  const checked: string[] = [];
  const { body, fireEvent, show } = await draw(AddBizScreen, {
    vm,
    onAdd: (b: AddBizSend) => sent.push(b),
    onCheckNumber: (number: string) => checked.push(number),
  });
  // The fixture number was checked and exists (lookup in AddBiz.json): the note shows and Add can act.
  assert.ok(body.getByText("We already have this business"));
  const number = body.getByLabelText("Owner's WhatsApp number");
  fireEvent.change(number, { target: { value: "082 555 0190" } });
  // The answer on screen was for the old number: the note is gone and a click posts nothing.
  assert.equal(body.queryByText("We already have this business"), null);
  const button = body.getByRole("button", { name: add });
  assert.equal(button.getAttribute("aria-disabled"), "true");
  fireEvent.click(button);
  assert.deepEqual(sent, [], "an unchecked edited number is never posted");
  // Leaving the field asks about the new number; once the wiring hands back its answer, Add acts again.
  fireEvent.focusOut(number);
  assert.deepEqual(checked, ["082 555 0190"]);
  const afterCheck: AddBizSend[] = [];
  show({
    vm: {
      ...vm,
      lookup: { state: "free", checkedNumber: "082 555 0190" },
    },
    onAdd: (b: AddBizSend) => afterCheck.push(b),
    onCheckNumber: (n: string) => checked.push(n),
  });
  assert.equal(
    body.getByRole("button", { name: add }).getAttribute("aria-disabled"),
    null,
  );
  fireEvent.click(body.getByRole("button", { name: add }));
  assert.deepEqual(afterCheck, [
    { name: "Bheki Auto Electric", number: "082 555 0190", area: "Tembisa" },
  ]);
});
