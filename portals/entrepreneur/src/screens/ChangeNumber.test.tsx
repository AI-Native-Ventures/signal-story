// entrepreneur/ChangeNumber: Send the code will not act until a new number is typed, then posts both numbers trimmed.
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, installDom } from "../../tests/unit/dom.ts";
import { ChangeNumberScreen } from "./ChangeNumber.tsx";
import type { ChangeNumberSend, ChangeNumberVm } from "./ChangeNumber.vm.ts";

installDom();
const vm = fixture<ChangeNumberVm>("ChangeNumber");

test("the number she has now shows, and Send will not act with no new number", async () => {
  const sent: ChangeNumberSend[] = [];
  const { body, fireEvent } = await draw(ChangeNumberScreen, {
    vm,
    onSendCode: (b) => sent.push(b),
  });
  assert.equal(
    (body.getByLabelText("Number now") as HTMLInputElement).value,
    "082 555 0190",
  );
  const send = body.getByRole("button", { name: "Send the code" });
  assert.equal(send.getAttribute("aria-disabled"), "true");
  fireEvent.click(send);
  assert.deepEqual(sent, []);
});

test("typing a new number lets Send post it as typed, trimmed", async () => {
  const sent: ChangeNumberSend[] = [];
  const { body, fireEvent } = await draw(ChangeNumberScreen, {
    vm,
    onSendCode: (b) => sent.push(b),
  });
  fireEvent.change(body.getByLabelText("New WhatsApp number"), {
    target: { value: "  071 555 0152  " },
  });
  const send = body.getByRole("button", { name: "Send the code" });
  assert.equal(send.getAttribute("aria-disabled") ?? undefined, undefined);
  fireEvent.click(send);
  assert.deepEqual(sent, [
    { currentNumber: "082 555 0190", newNumber: "071 555 0152" },
  ]);
});
