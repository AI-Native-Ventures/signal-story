// entrepreneur/Hours: Monday to Saturday pills (no Sunday), the view model's picks start pressed, tapping
// toggles them, the week band is one pick, and Save posts one request with everything on screen, week-ordered.
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, installDom } from "../../tests/unit/dom.ts";
import { HoursScreen } from "./Hours.tsx";
import { type HoursSend, type HoursVm, orderedDays } from "./Hours.vm.ts";

installDom();
const vm = fixture<HoursVm>("Hours");

test("Mon to Sat are drawn and Sunday is not; the view model's picks start pressed", async () => {
  const { body } = await draw(HoursScreen, { vm });
  for (const day of ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]) {
    assert.ok(body.getByRole("button", { name: day }));
  }
  assert.equal(body.queryByRole("button", { name: "Sun" }), null);
  assert.equal(
    body.getByRole("button", { name: "Mon" }).getAttribute("aria-pressed"),
    "true",
  );
  assert.equal(
    body.getByRole("button", { name: "Sat" }).getAttribute("aria-pressed"),
    "false",
  );
  assert.equal(
    body.getByRole("button", { name: "Morning" }).getAttribute("aria-pressed"),
    "true",
  );
  assert.equal(
    body.getByRole("button", { name: "10 to 20" }).getAttribute("aria-pressed"),
    "true",
  );
});

test("tapping toggles days and times, the week band takes one pick, and Save posts one request", async () => {
  const sent: HoursSend[] = [];
  const { body, fireEvent } = await draw(HoursScreen, {
    vm,
    onSave: (b) => sent.push(b),
  });
  fireEvent.click(body.getByRole("button", { name: "Sat" }));
  fireEvent.click(body.getByRole("button", { name: "Tue" }));
  fireEvent.click(body.getByRole("button", { name: "Afternoon" }));
  fireEvent.click(body.getByRole("button", { name: "Over 20" }));
  assert.equal(
    body.getByRole("button", { name: "10 to 20" }).getAttribute("aria-pressed"),
    "false",
  );
  assert.equal(
    body.getByRole("button", { name: "Over 20" }).getAttribute("aria-pressed"),
    "true",
  );
  fireEvent.click(body.getByRole("button", { name: "Save" }));
  assert.deepEqual(sent, [
    {
      days: ["mon", "wed", "thu", "fri", "sat"],
      timesOfDay: ["morning", "afternoon"],
      hoursPerWeek: "over20",
    },
  ]);
});

test("days come out in week order whatever order they were tapped in", () => {
  assert.deepEqual(orderedDays(["sat", "mon", "wed"]), ["mon", "wed", "sat"]);
  assert.deepEqual(orderedDays([]), []);
});
