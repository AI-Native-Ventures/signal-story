// entrepreneur/Waiting behaviour: the place in line comes from the view model, and "Take me off the list" is a tap the owner of
// the view model hears. The pixels and the exact copy are checked by `pnpm -C portals/entrepreneur test:screens`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { installDom, testing } from "../../tests/unit/entry/dom-kit.ts";
import type { WaitingVm } from "./Waiting.vm.ts";

const fixture: WaitingVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/entrepreneur/Waiting.json",
    ),
    "utf8",
  ),
);

installDom();

async function draw(vm: WaitingVm, onLeave?: () => void) {
  const { render, within, fireEvent } = await testing();
  const { WaitingScreen } = await import("./Waiting.tsx");
  const view = render(<WaitingScreen vm={vm} onLeave={onLeave} />);
  return { ...view, fireEvent, body: within(document.body), WaitingScreen };
}

test("position 3 reads You are number 3 in line, and the place row says 3", async () => {
  const { body } = await draw(fixture);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "You are good. We are full.",
  );
  assert.ok(
    body.getByText(
      "We only take on as many people as we have calls for. You are number 3 in line.",
    ),
  );
  assert.equal(
    body.getByText("Your place").nextElementSibling?.textContent,
    "3",
  );
  assert.equal(
    body.getByText("We will message you").nextElementSibling?.textContent,
    "On WhatsApp",
  );
  assert.ok(body.getByText("Waiting list"));
  assert.ok(body.getByText("Nandi P."), "the name is at the top right");
});

test("a new position changes both places it is shown (nothing is seeded once)", async () => {
  const { body, rerender, WaitingScreen } = await draw(fixture);
  rerender(<WaitingScreen vm={{ name: "Thabo M.", position: 1 }} />);
  assert.ok(
    body.getByText(
      "We only take on as many people as we have calls for. You are number 1 in line.",
    ),
  );
  assert.equal(
    body.getByText("Your place").nextElementSibling?.textContent,
    "1",
  );
  assert.ok(body.getByText("Thabo M."));
  assert.equal(body.queryByText("Nandi P."), null);
});

test("Take me off the list calls onLeave once per tap", async () => {
  const calls: number[] = [];
  const { body, fireEvent } = await draw(fixture, () => calls.push(1));
  fireEvent.click(body.getByRole("button", { name: "Take me off the list" }));
  assert.equal(calls.length, 1);
});
