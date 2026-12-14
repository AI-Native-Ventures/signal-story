// entrepreneur/SignCode behaviour: a 429 on "Send it again" shows the server's wait as a countdown, a 401 wrong_code is the boxes'
// error state and empties them. The same page, with the same rules, is the apply flow's code page (ConfirmNumber.test.tsx
// runs the rest of them). The pixels and the exact copy are checked by `pnpm -C portals/entrepreneur test:screens`.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { afterEach, mock, test } from "node:test";
import { useState } from "react";
import { testing, installDom } from "../../tests/unit/entry/dom-kit.ts";
import {
  checkFailed,
  checkStarted,
  resendDone,
  resendFailed,
  tick,
} from "./CodeStep.vm.ts";
import type { SignCodeVm } from "./SignCode.vm.ts";

const fixture: SignCodeVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/entrepreneur/SignCode.json",
    ),
    "utf8",
  ),
);

installDom();
afterEach(() => mock.timers.reset());

type Answer =
  | { status: number; code?: string; retryAfterSeconds?: number }
  | "ok";

/** The sign-in code page as the route holds it: Continue and Send it again ask a fake server that answers `answers`. */
async function draw(
  start: SignCodeVm,
  answers: { verify?: Answer; resend?: Answer },
) {
  const { render, within, fireEvent, act } = await testing();
  const { SignCodeScreen } = await import("./SignCode.tsx");
  const seen = { vm: start, verified: 0, resent: 0 };
  function Host() {
    const [vm, setVm] = useState(start);
    seen.vm = vm;
    return (
      <SignCodeScreen
        vm={vm}
        onChange={setVm}
        onTick={() => setVm((now) => tick(now))}
        onContinue={() => {
          seen.verified += 1;
          setVm((now) => {
            const started = checkStarted(now);
            const answer = answers.verify ?? "ok";
            return answer === "ok" ? started : checkFailed(started, answer);
          });
        }}
        onResend={() => {
          seen.resent += 1;
          setVm((now) => {
            const answer = answers.resend ?? "ok";
            return answer === "ok"
              ? resendDone(now, { retryAfterSeconds: 30 })
              : resendFailed(now, answer);
          });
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

test("the board's data: 4, 8 and 2 in the boxes, the number, and a back arrow to sign in", async () => {
  const { body, boxes } = await draw(fixture, {});
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Enter your code",
  );
  assert.ok(body.getByText("We sent it on WhatsApp to 082 555 0190."));
  assert.deepEqual(
    boxes().map((box) => box.value),
    ["4", "8", "2", "", "", ""],
  );
  assert.equal(
    body.getByRole("link", { name: "Back" }).getAttribute("href"),
    "/sign-in",
  );
  assert.equal(
    body
      .getByRole("button", { name: "Send it again" })
      .getAttribute("aria-disabled"),
    null,
  );
});

test("429 retryAfterSeconds 30 on Send it again shows the countdown, and the button comes back after it", async () => {
  mock.timers.enable({ apis: ["setInterval"] });
  const { body, fireEvent, act, seen } = await draw(fixture, {
    resend: { status: 429, code: "too_many_codes", retryAfterSeconds: 30 },
  });
  fireEvent.click(body.getByRole("button", { name: "Send it again" }));
  assert.equal(seen.resent, 1);
  const again = () => body.getByRole("button", { name: /^Send it again/ });
  assert.equal(again().textContent, "Send it again in 30 s");
  assert.equal(again().getAttribute("aria-disabled"), "true");
  fireEvent.click(again());
  assert.equal(seen.resent, 1, "a tap during the wait sends nothing");
  act(() => mock.timers.tick(10_000));
  assert.equal(again().textContent, "Send it again in 20 s");
  act(() => mock.timers.tick(20_000));
  assert.equal(again().textContent, "Send it again");
  assert.equal(again().getAttribute("aria-disabled"), null);
});

test("a 429 with a longer wait (five codes an hour) counts down from that number", async () => {
  mock.timers.enable({ apis: ["setInterval"] });
  const { body, fireEvent, act } = await draw(fixture, {
    resend: { status: 429, retryAfterSeconds: 2400 },
  });
  fireEvent.click(body.getByRole("button", { name: "Send it again" }));
  assert.equal(
    body.getByRole("button", { name: /^Send it again/ }).textContent,
    "Send it again in 2400 s",
  );
  act(() => mock.timers.tick(5_000));
  assert.equal(
    body.getByRole("button", { name: /^Send it again/ }).textContent,
    "Send it again in 2395 s",
  );
});

test("a new code starts the 30 second wait and empties the boxes", async () => {
  mock.timers.enable({ apis: ["setInterval"] });
  const { body, fireEvent, boxes } = await draw(fixture, { resend: "ok" });
  fireEvent.click(body.getByRole("button", { name: "Send it again" }));
  assert.deepEqual(
    boxes().map((box) => box.value),
    ["", "", "", "", "", ""],
  );
  assert.equal(
    body.getByRole("button", { name: /^Send it again/ }).textContent,
    "Send it again in 30 s",
  );
});

test("401 wrong_code shows the error state and clears the boxes", async () => {
  const { body, fireEvent, boxes, seen } = await draw(
    { ...fixture, code: "482917" },
    { verify: { status: 401, code: "wrong_code" } },
  );
  assert.deepEqual(
    boxes().map((box) => box.value),
    ["4", "8", "2", "9", "1", "7"],
  );
  fireEvent.click(body.getByRole("button", { name: "Continue" }));
  assert.equal(seen.verified, 1);
  assert.deepEqual(
    boxes().map((box) => box.value),
    ["", "", "", "", "", ""],
    "the boxes are cleared",
  );
  assert.ok(body.getByText("That code is not right. Try again."));
  assert.equal(boxes()[0]?.getAttribute("aria-invalid"), "true");
  assert.equal(
    body
      .getByRole("button", { name: "Continue" })
      .getAttribute("aria-disabled"),
    "true",
    "nothing to continue with",
  );
  fireEvent.change(boxes()[0] as HTMLElement, { target: { value: "7" } });
  assert.equal(
    boxes()[0]?.getAttribute("aria-invalid"),
    null,
    "typing again takes the error away",
  );
  assert.equal(body.queryByText("That code is not right. Try again."), null);
});

test("Continue asks once per tap and only with six digits", async () => {
  const { body, fireEvent, seen } = await draw(fixture, {});
  fireEvent.click(body.getByRole("button", { name: "Continue" }));
  assert.equal(seen.verified, 0, "three digits are not a code");
  const full = await draw({ ...fixture, code: "482917" }, {});
  fireEvent.click(
    full.body.getAllByRole("button", { name: "Continue" })[1] as HTMLElement,
  );
  assert.equal(full.seen.verified, 1);
});
