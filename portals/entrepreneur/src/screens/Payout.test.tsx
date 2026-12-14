// entrepreneur/Payout: every field is required and the ID number is 13 digits only before Save will act, Save
// posts the four fields as typed, and the saved view shows only the bank and the account's last 4.
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, installDom } from "../../tests/unit/dom.ts";
import { PayoutScreen } from "./Payout.tsx";
import {
  type PayoutSend,
  type PayoutVm,
  canSavePayout,
  isValidIdNumber,
} from "./Payout.vm.ts";

installDom();
const vm = fixture<PayoutVm>("Payout");
const formVm: Extract<PayoutVm, { state: "form" }> = {
  state: "form",
  frame: vm.frame,
  name: "Thabo Mokoena",
  idNumber: "",
  bank: "Capitec",
  accountNumber: "",
  banks: ["Capitec", "FNB", "Standard Bank", "Absa", "Nedbank"],
};
const savedVm: PayoutVm = {
  state: "saved",
  frame: vm.frame,
  saved: { bank: "Capitec", last4: "4410" },
};

test("the ID number is 13 digits and nothing else", () => {
  assert.equal(isValidIdNumber("8001015009087"), true);
  // Surrounding spaces are trimmed before the check, as the send path trims: pinned so the choice is explicit.
  assert.equal(isValidIdNumber(" 8001015009087 "), true);
  assert.equal(isValidIdNumber("800101500908"), false);
  assert.equal(isValidIdNumber("800101500908X"), false);
  assert.equal(isValidIdNumber("8001 0150 09087"), false);
  assert.equal(isValidIdNumber(""), false);
});

test("Save will not act until every field is filled and the ID is 13 digits", async () => {
  const sent: PayoutSend[] = [];
  const { body, fireEvent } = await draw(PayoutScreen, {
    vm,
    onSave: (b) => sent.push(b),
  });
  const save = body.getByRole("button", { name: "Save" });
  assert.equal(save.getAttribute("aria-disabled"), "true", "no ID number yet");
  fireEvent.click(save);
  assert.deepEqual(sent, []);
  fireEvent.change(body.getByLabelText("ID number"), {
    target: { value: "800101500908" },
  });
  assert.equal(
    save.getAttribute("aria-disabled"),
    "true",
    "12 digits is not enough",
  );
  fireEvent.change(body.getByLabelText("ID number"), {
    target: { value: "8001015009087" },
  });
  assert.equal(
    save.getAttribute("aria-disabled"),
    "true",
    "account number still missing",
  );
  fireEvent.change(body.getByLabelText("Account number"), {
    target: { value: "1234567890" },
  });
  assert.equal(save.getAttribute("aria-disabled") ?? undefined, undefined);
  fireEvent.click(save);
  assert.deepEqual(sent, [
    {
      nameOnId: "Thabo Mokoena",
      idNumber: "8001015009087",
      bank: "Capitec",
      accountNumber: "1234567890",
    },
  ]);
});

test("canSavePayout needs every field, trimmed", () => {
  const good: PayoutSend = {
    nameOnId: "Thabo Mokoena",
    idNumber: "8001015009087",
    bank: "Capitec",
    accountNumber: "1234567890",
  };
  assert.equal(canSavePayout(good), true);
  assert.equal(canSavePayout({ ...good, nameOnId: "  " }), false);
  assert.equal(canSavePayout({ ...good, bank: "" }), false);
  assert.equal(canSavePayout({ ...good, accountNumber: " " }), false);
});

test("the saved view shows the bank and the last 4 only, never the full account number", async () => {
  const { body } = await draw(PayoutScreen, { vm: savedVm });
  assert.ok(body.getByText("Capitec"));
  assert.ok(body.getByText("ending 4410"));
  assert.equal(body.queryByLabelText("ID number"), null, "the form is gone");
  assert.equal(body.queryByLabelText("Account number"), null);
});

test("the saved state cannot carry a full account number: there is no field for it", () => {
  assert.equal("accountNumber" in savedVm, false);
  assert.equal(
    JSON.stringify(savedVm).includes("1234567890"),
    false,
    "no full number anywhere in the saved state",
  );
  const leaked: PayoutVm = {
    state: "saved",
    frame: vm.frame,
    saved: { bank: "Capitec", last4: "4410" },
    // @ts-expect-error the saved state has no accountNumber field, so a full number cannot be put into it
    accountNumber: "1234567890",
  };
  void leaked;
});

test("the bank is a dropdown of the view model's banks, and the picked bank is what Save posts", async () => {
  const sent: PayoutSend[] = [];
  const { body, fireEvent } = await draw(PayoutScreen, {
    vm: formVm,
    onSave: (b) => sent.push(b),
  });
  const trigger = body.getByRole("combobox", {
    name: "Bank",
  }) as HTMLInputElement;
  assert.equal(
    trigger.value,
    "Capitec",
    "the pre-filled bank shows in the field",
  );
  assert.equal(trigger.readOnly, true, "the bank cannot be typed over");
  assert.equal(
    body.queryByRole("listbox"),
    null,
    "the menu is closed: the trigger shows the pre-filled bank, as the board draws it",
  );
  fireEvent.click(trigger);
  const menu = body.getByRole("listbox");
  for (const bank of formVm.banks)
    assert.ok(menu.textContent?.includes(bank), `menu offers ${bank}`);
  fireEvent.click(body.getByRole("option", { name: "FNB" }));
  assert.equal(body.queryByRole("listbox"), null, "picking closes the menu");
  assert.equal(trigger.value, "FNB", "the field now shows the picked bank");
  fireEvent.change(body.getByLabelText("ID number"), {
    target: { value: "8001015009087" },
  });
  fireEvent.change(body.getByLabelText("Account number"), {
    target: { value: "1234567890" },
  });
  fireEvent.click(body.getByRole("button", { name: "Save" }));
  assert.deepEqual(sent, [
    {
      nameOnId: "Thabo Mokoena",
      idNumber: "8001015009087",
      bank: "FNB",
      accountNumber: "1234567890",
    },
  ]);
});

test("Change in the saved view reports back to the wiring", async () => {
  let edits = 0;
  const { body, fireEvent } = await draw(PayoutScreen, {
    vm: savedVm,
    onEdit: () => {
      edits += 1;
    },
  });
  fireEvent.click(body.getByRole("button", { name: "Change" }));
  assert.equal(edits, 1);
});
