// entrepreneur/Declined behaviour: the apply-again day is written from applyAgainFrom, the reason is shown as given, and
// "Hear a good example" is a tap the owner of the view model hears. The pixels and the exact copy are checked by
// `pnpm -C portals/entrepreneur test:screens`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { installDom, testing } from "../../tests/unit/entry/dom-kit.ts";
import { type DeclinedVm, dayOf, firstName } from "./Declined.vm.ts";

const fixture: DeclinedVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/entrepreneur/Declined.json",
    ),
    "utf8",
  ),
);

installDom();

async function draw(vm: DeclinedVm, onExample?: () => void) {
  const { render, within, fireEvent } = await testing();
  const { DeclinedScreen } = await import("./Declined.tsx");
  const view = render(<DeclinedScreen vm={vm} onExample={onExample} />);
  return { ...view, fireEvent, body: within(document.body), DeclinedScreen };
}

const strong = (text: string) => (_: string, node: Element | null) =>
  node?.tagName === "STRONG" && node.textContent === text;

test("applyAgainFrom 2027-01-08 reads You can apply again from 8 January, the day in bold", async () => {
  const { body } = await draw(fixture);
  const day = body.getByText(strong("8 January"));
  assert.equal(
    day.parentElement?.textContent,
    "You can apply again from 8 January.",
  );
});

test("the thanks uses the first name and the reason follows as given", async () => {
  const { body } = await draw(fixture);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Not this time",
  );
  assert.ok(
    body.getByText(
      "Thank you for applying, Nandi. Your voice note did not get to the price or the next step.",
    ),
  );
  assert.ok(body.getByText("Nandi P."));
  assert.equal(firstName("  Nandi   P. "), "Nandi");
});

test("every month is written, a day is not zero padded, and a date that is not real is not shown", async () => {
  const { body, rerender, DeclinedScreen } = await draw(fixture);
  const months = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
  ];
  for (const [index, month] of months.entries()) {
    const iso = `2027-${String(index + 1).padStart(2, "0")}-05`;
    rerender(<DeclinedScreen vm={{ ...fixture, applyAgainFrom: iso }} />);
    assert.ok(body.getByText(strong(`5 ${month}`)), iso);
  }
  assert.deepEqual(dayOf("2027-02-29"), null);
  assert.deepEqual(dayOf("2028-02-29"), { day: 29, month: 2 });
  assert.deepEqual(dayOf("8 January"), null);
  rerender(<DeclinedScreen vm={{ ...fixture, applyAgainFrom: "soon" }} />);
  assert.equal(body.queryByText(/apply again/), null);
});

test("no reason leaves only the thanks, and a new view model replaces the old text", async () => {
  const { body, rerender, DeclinedScreen } = await draw({
    ...fixture,
    reason: "   ",
  });
  assert.ok(body.getByText("Thank you for applying, Nandi."));
  rerender(
    <DeclinedScreen
      vm={{
        name: "Thabo M.",
        reason: "We are full.",
        applyAgainFrom: "2027-03-01",
      }}
    />,
  );
  assert.ok(body.getByText("Thank you for applying, Thabo. We are full."));
  assert.ok(body.getByText(strong("1 March")));
});

test("Hear a good example calls onExample once per tap", async () => {
  const calls: number[] = [];
  const { body, fireEvent } = await draw(fixture, () => calls.push(1));
  fireEvent.click(body.getByRole("button", { name: "Hear a good example" }));
  assert.equal(calls.length, 1);
});
