// entrepreneur/Code (Confirm the number) behaviour: six digits enable Continue, "Send it again" waits out the 30 second gap with a
// countdown, a wrong code is the boxes' error state. The same page is the sign-in code page, so these rules (CodeStep.vm.ts)
// are also run by SignCode.test.tsx against the sign-in screen. The pixels and the exact copy are checked by
// `pnpm -C portals/entrepreneur test:screens` (entrepreneur/Code).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { afterEach, mock, test } from "node:test";
import { useState } from "react";
import { installDom, testing } from "../../tests/unit/entry/dom-kit.ts";
import {
  checkFailed,
  checkStarted,
  freshCodeStep,
  resendDone,
  resendFailed,
  tick,
  typeCode,
} from "./CodeStep.vm.ts";
import type { ConfirmNumberVm } from "./ConfirmNumber.vm.ts";

const fixture: ConfirmNumberVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/entrepreneur/Code.json",
    ),
    "utf8",
  ),
);

installDom();
afterEach(() => mock.timers.reset());

/** The screen with a view model of its own, as the route will hold it, ticking the way the route will. */
async function draw(start: ConfirmNumberVm) {
  const { render, within, fireEvent, act } = await testing();
  const { ConfirmNumberScreen } = await import("./ConfirmNumber.tsx");
  const seen = { vm: start, continued: 0, resent: 0 };
  function Host() {
    const [vm, setVm] = useState(start);
    seen.vm = vm;
    return (
      <ConfirmNumberScreen
        vm={vm}
        onChange={setVm}
        onTick={() => setVm((now) => tick(now))}
        onContinue={() => {
          seen.continued += 1;
        }}
        onResend={() => {
          seen.resent += 1;
        }}
      />
    );
  }
  const view = render(<Host />);
  const body = within(document.body);
  return {
    ...view,
    fireEvent,
    act,
    body,
    seen,
    boxes: () => body.getAllByRole("textbox") as HTMLInputElement[],
  };
}

const paste = (
  box: HTMLElement,
  text: string,
  fireEvent: Awaited<ReturnType<typeof testing>>["fireEvent"],
) => fireEvent.paste(box, { clipboardData: { getData: () => text } });

test("the board's data: six boxes with 4, 8 and 2 in them and the number the code went to", async () => {
  const { body, boxes } = await draw(fixture);
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Enter your code",
  );
  assert.ok(body.getByText("We sent it on WhatsApp to 073 555 0118."));
  assert.deepEqual(
    boxes().map((box) => box.value),
    ["4", "8", "2", "", "", ""],
  );
  assert.equal(
    body.getByRole("link", { name: "Back" }).getAttribute("href"),
    "/join/about",
  );
});

test("Continue is disabled until all 6 digits are in, then it calls onContinue once", async () => {
  const { body, boxes, fireEvent, seen } = await draw({ ...fixture, code: "" });
  const cont = () => body.getByRole("button", { name: "Continue" });
  assert.equal(cont().getAttribute("aria-disabled"), "true");
  for (const [index, digit] of ["1", "2", "3", "4", "5"].entries())
    fireEvent.change(boxes()[index] as HTMLElement, {
      target: { value: digit },
    });
  assert.equal(seen.vm.code, "12345");
  assert.equal(
    cont().getAttribute("aria-disabled"),
    "true",
    "five digits are not a code",
  );
  fireEvent.click(cont());
  assert.equal(seen.continued, 0);
  fireEvent.change(boxes()[5] as HTMLElement, { target: { value: "6" } });
  assert.equal(seen.vm.code, "123456");
  assert.equal(cont().getAttribute("aria-disabled"), null);
  fireEvent.click(cont());
  assert.equal(seen.continued, 1);
});

test("a pasted code fills the boxes, and letters and spaces are dropped", async () => {
  const { body, boxes, fireEvent, seen } = await draw({ ...fixture, code: "" });
  paste(boxes()[0] as HTMLElement, " 48 2-9x1 7", fireEvent);
  assert.equal(seen.vm.code, "482917");
  assert.equal(
    body
      .getByRole("button", { name: "Continue" })
      .getAttribute("aria-disabled"),
    null,
  );
  assert.equal(
    typeCode(fixture, "12a3 4567 89").code,
    "123456",
    "only digits, only six",
  );
});

test("while checking, Continue shows the loading look and a tap does nothing", async () => {
  const { body, fireEvent, seen, boxes } = await draw(
    checkStarted({ ...fixture, code: "482917" }),
  );
  const cont = body.getByRole("button", { name: "Continue" });
  assert.equal(cont.getAttribute("aria-busy"), "true");
  fireEvent.click(cont);
  assert.equal(seen.continued, 0);
  assert.ok(
    boxes().every((box) => box.disabled),
    "the boxes are locked while the code is being checked",
  );
});

test('"Send it again" is disabled for 30 seconds with a countdown, then works', async () => {
  mock.timers.enable({ apis: ["setInterval"] });
  const { body, fireEvent, act, seen } = await draw(
    freshCodeStep("/join/about", "073 555 0118"),
  );
  const again = () => body.getByRole("button", { name: /^Send it again/ });
  assert.equal(again().textContent, "Send it again in 30 s");
  assert.equal(again().getAttribute("aria-disabled"), "true");
  fireEvent.click(again());
  assert.equal(seen.resent, 0, "a tap during the wait sends nothing");

  act(() => mock.timers.tick(1000));
  assert.equal(again().textContent, "Send it again in 29 s");
  act(() => mock.timers.tick(28_000));
  assert.equal(again().textContent, "Send it again in 1 s");
  assert.equal(again().getAttribute("aria-disabled"), "true");
  act(() => mock.timers.tick(1000));
  assert.equal(again().textContent, "Send it again");
  assert.equal(again().getAttribute("aria-disabled"), null);
  fireEvent.click(again());
  assert.equal(seen.resent, 1);
  act(() => mock.timers.tick(5000));
  assert.equal(seen.vm.resendIn, 0, "the clock stops at zero");
});

test("without onTick the countdown still runs, through onChange", async () => {
  mock.timers.enable({ apis: ["setInterval"] });
  const { render, within, act } = await testing();
  const { ConfirmNumberScreen } = await import("./ConfirmNumber.tsx");
  const seen = { vm: { ...fixture, resendIn: 30 } };
  function Host() {
    const [vm, setVm] = useState(seen.vm);
    seen.vm = vm;
    return <ConfirmNumberScreen vm={vm} onChange={setVm} />;
  }
  render(<Host />);
  const body = within(document.body);
  const again = () => body.getByRole("button", { name: /^Send it again/ });
  assert.equal(again().textContent, "Send it again in 30 s");
  act(() => mock.timers.tick(1000));
  assert.equal(
    again().textContent,
    "Send it again in 29 s",
    "one second passes with no onTick supplied",
  );
  // One act per second, as the seconds really pass: between two real seconds the page has rendered the last tick.
  for (let left = 29; left > 0; left -= 1) act(() => mock.timers.tick(1000));
  assert.equal(again().textContent, "Send it again");
  assert.equal(again().getAttribute("aria-disabled"), null);
  assert.equal(seen.vm.resendIn, 0);
});

test("no timer runs when the wait is over, and the one that runs stops at zero", async () => {
  mock.timers.enable({ apis: ["setInterval"] });
  const { body, act, seen } = await draw({ ...fixture, resendIn: 2 });
  act(() => mock.timers.tick(2000));
  assert.equal(
    body
      .getByRole("button", { name: "Send it again" })
      .getAttribute("aria-disabled"),
    null,
  );
  act(() => mock.timers.tick(10_000));
  assert.equal(seen.vm.resendIn, 0);
});

test("a wrong code is the boxes' error state with a sentence, and typing again clears it", async () => {
  const wrong = checkFailed(
    { ...fixture, code: "482917", checking: true },
    { status: 401, code: "wrong_code" },
  );
  assert.equal(wrong.code, "", "a wrong code empties the boxes");
  assert.equal(wrong.checking, false);
  const { body, boxes, fireEvent } = await draw(wrong);
  assert.ok(body.getByText("That code is not right. Try again."));
  assert.equal(boxes()[0]?.getAttribute("aria-invalid"), "true");
  fireEvent.change(boxes()[0] as HTMLElement, { target: { value: "5" } });
  assert.equal(body.queryByText("That code is not right. Try again."), null);
  assert.equal(boxes()[0]?.getAttribute("aria-invalid"), null);
});

test("the other failures: too many tries empties the boxes, a lost connection keeps the digits", async () => {
  const many = checkFailed(
    { ...fixture, code: "482917", checking: true },
    { status: 429, retryAfterSeconds: 30 },
  );
  assert.deepEqual([many.problem, many.code], ["too_many", ""]);
  const lost = checkFailed(
    { ...fixture, code: "482917", checking: true },
    { status: 0, code: "network" },
  );
  assert.deepEqual([lost.problem, lost.code], ["network", "482917"]);
  const { body, boxes } = await draw(lost);
  assert.ok(body.getByRole("alert"));
  assert.deepEqual(
    boxes()
      .map((box) => box.value)
      .join(""),
    "482917",
  );
});

test("resend answers: a new code empties the boxes and restarts the wait; a 429 shows the server's wait", () => {
  const typed = { ...fixture, code: "482", resendIn: 0 };
  assert.deepEqual(
    [resendDone(typed).code, resendDone(typed).resendIn],
    ["", 30],
  );
  assert.equal(resendDone(typed, { retryAfterSeconds: 45 }).resendIn, 45);
  assert.equal(
    resendFailed(typed, { status: 429, retryAfterSeconds: 30 }).resendIn,
    30,
  );
  assert.equal(
    resendFailed(typed, { status: 429 }).resendIn,
    30,
    "no number: the 30 second gap",
  );
  assert.equal(
    resendFailed(typed, { status: 429, retryAfterSeconds: 2400 }).resendIn,
    2400,
  );
  assert.equal(
    resendFailed(typed, { status: 0, code: "network" }).problem,
    "network",
  );
  const afterNetwork = resendFailed(typed, { status: 0, code: "network" });
  assert.equal(
    resendFailed(afterNetwork, { status: 429, retryAfterSeconds: 30 }).problem,
    null,
    "a 429 after a network failure takes the stale sentence away",
  );
  assert.equal(tick({ ...typed, resendIn: 0 }).resendIn, 0);
  assert.equal(tick({ ...typed, resendIn: 3 }).resendIn, 2);
});

test("a new view model changes the page: another number, another code", async () => {
  const { render, within } = await testing();
  const { ConfirmNumberScreen } = await import("./ConfirmNumber.tsx");
  const view = render(<ConfirmNumberScreen vm={fixture} />);
  const body = within(document.body);
  view.rerender(
    <ConfirmNumberScreen
      vm={{ ...fixture, cell: "082 555 0190", code: "9" }}
    />,
  );
  assert.ok(body.getByText("We sent it on WhatsApp to 082 555 0190."));
  assert.deepEqual(
    (body.getAllByRole("textbox") as HTMLInputElement[]).map(
      (box) => box.value,
    ),
    ["9", "", "", "", "", ""],
  );
});
