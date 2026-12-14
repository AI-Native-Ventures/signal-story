// entrepreneur/Leave: what stops follows the view model, Leave is a danger text button that needs a reason
// and asks once more in a modal before anything is posted, and Stay posts nothing.
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, installDom } from "../../tests/unit/dom.ts";
import { LeaveScreen } from "./Leave.tsx";
import type { LeaveSend, LeaveVm } from "./Leave.vm.ts";

installDom();
const vm = fixture<LeaveVm>("Leave");

test("what stops on her last day follows the view model", async () => {
  const { body } = await draw(LeaveScreen, { vm });
  assert.ok(body.getByText("Your commission stops"));
  assert.ok(body.getByText("R800 a month from 10 clients"));
  assert.ok(body.getByText("Your support pay stops"));
  assert.ok(body.getByText("Nomsa Beauty moves to someone else"));
  assert.ok(body.getByText("You get a final payout"));
  assert.ok(body.getByText("For December so far, on 31 December"));
});

test("Leave needs a reason: with none typed it will not act, and no modal opens", async () => {
  const left: LeaveSend[] = [];
  const { body, fireEvent } = await draw(LeaveScreen, {
    vm,
    onLeave: (b) => left.push(b),
  });
  const leave = body.getByRole("button", { name: "Leave Signal Story" });
  assert.equal(leave.getAttribute("aria-disabled"), "true");
  fireEvent.click(leave);
  assert.equal(body.queryByRole("dialog"), null);
  assert.deepEqual(left, []);
});

test("with a reason, Leave asks once more in a modal and only the modal's Leave posts", async () => {
  const left: LeaveSend[] = [];
  const { body, fireEvent } = await draw(LeaveScreen, {
    vm,
    onLeave: (b) => left.push(b),
  });
  fireEvent.change(body.getByLabelText("Why are you leaving?"), {
    target: { value: "  Moving overseas  " },
  });
  fireEvent.click(body.getByRole("button", { name: "Leave Signal Story" }));
  const dialog = body.getByRole("dialog");
  assert.ok(dialog.textContent?.includes("Leave Signal Story?"));
  assert.ok(
    dialog.textContent?.includes("Your final payout is still paid."),
    "the modal does not overstate against the final payout row",
  );
  assert.deepEqual(left, [], "nothing posted yet");
  const leaveButtons = body.getAllByRole("button", {
    name: "Leave Signal Story",
  });
  fireEvent.click(leaveButtons[leaveButtons.length - 1] as HTMLElement);
  assert.deepEqual(left, [{ reason: "Moving overseas" }]);
});

test("Stay posts nothing at all", async () => {
  const left: LeaveSend[] = [];
  let stays = 0;
  const { body, fireEvent } = await draw(LeaveScreen, {
    vm: { ...vm, reason: "Moving overseas" },
    onLeave: (b) => left.push(b),
    onStay: () => {
      stays += 1;
    },
  });
  fireEvent.click(body.getByRole("button", { name: "Stay" }));
  assert.equal(stays, 1);
  assert.deepEqual(left, []);
});
