// entrepreneur/Applied behaviour: the six steps in order with the first done and the second current, and the numbers from the
// view model. The pixels and the exact copy are checked by `pnpm -C portals/entrepreneur test:screens`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { installDom, testing } from "../../tests/unit/entry/dom-kit.ts";
import type { AppliedVm } from "./Applied.vm.ts";

const fixture: AppliedVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/entrepreneur/Applied.json",
    ),
    "utf8",
  ),
);

installDom();

async function draw(vm: AppliedVm) {
  const { render, within } = await testing();
  const { AppliedScreen } = await import("./Applied.tsx");
  const view = render(<AppliedScreen vm={vm} />);
  return { ...view, body: within(document.body), AppliedScreen };
}

test("the six steps are an ordered list: done, current, then four still to come", async () => {
  const { body } = await draw(fixture);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "We have your application",
  );
  assert.ok(body.getByText("You will hear from us on WhatsApp within 2 days."));
  const items = body.getAllByRole("listitem");
  assert.deepEqual(
    items.map((li) => li.textContent),
    [
      "AppliedToday",
      "2We listen and decideWithin 2 days",
      "3You sign the agreement",
      "4Training15 minutes on your phone",
      "55 trial calls",
      "6You get your full list of calls",
    ],
  );
  assert.equal(
    items[1]?.querySelector("[aria-current='step']")?.textContent,
    "2",
  );
  assert.equal(
    items[0]?.querySelector("[role='img']")?.getAttribute("aria-label"),
    "Done",
  );
  assert.equal(
    items.filter((li) => li.querySelector("[aria-current='step']") !== null)
      .length,
    1,
  );
});

test("the numbers come from the view model (nothing is seeded once)", async () => {
  const { body, rerender, AppliedScreen } = await draw(fixture);
  rerender(
    <AppliedScreen
      vm={{
        appliedOn: "3 December",
        decideWithin: "3 days",
        trainingMinutes: 20,
        trialCalls: 4,
      }}
    />,
  );
  assert.ok(body.getByText("You will hear from us on WhatsApp within 3 days."));
  assert.ok(body.getByText("3 December"));
  assert.ok(body.getByText("Within 3 days"));
  assert.ok(body.getByText("20 minutes on your phone"));
  assert.ok(body.getByText("4 trial calls"));
});
