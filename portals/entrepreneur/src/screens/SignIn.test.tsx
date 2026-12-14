// entrepreneur/SignIn behaviour: "Send my code" waits for 9 digits, a submit hands over the number as typed and the code page
// shows it. The pixels and the exact copy are checked by `pnpm -C portals/entrepreneur test:screens` (entrepreneur/SignIn).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { useState } from "react";
import { testing, installDom } from "../../tests/unit/entry/dom-kit.ts";
import { freshCodeStep } from "./CodeStep.vm.ts";
import {
  type SignInVm,
  canSendCode,
  digitCount,
  emptySignIn,
  numberTyped,
  sendFailed,
  sendStarted,
} from "./SignIn.vm.ts";

const fixture: SignInVm = JSON.parse(
  readFileSync(
    path.resolve(
      import.meta.dirname,
      "../../../../ui-refs/fixtures/entrepreneur/SignIn.json",
    ),
    "utf8",
  ),
);

installDom();

/** The screen with a view model of its own, as the route will hold it. */
async function draw(start: SignInVm) {
  const { render, within, fireEvent } = await testing();
  const { SignInScreen } = await import("./SignIn.tsx");
  const seen = { vm: start, submitted: [] as string[] };
  function Host() {
    const [vm, setVm] = useState(start);
    seen.vm = vm;
    return (
      <SignInScreen
        vm={vm}
        onChange={setVm}
        onSubmit={(cell) => {
          seen.submitted.push(cell);
        }}
      />
    );
  }
  const view = render(<Host />);
  return { ...view, fireEvent, body: within(document.body), seen };
}

const send = (body: Awaited<ReturnType<typeof draw>>["body"]) =>
  body.getByRole("button", { name: "Send my code" });

test("the board's data: the title, the line under it and the typed number", async () => {
  const { body } = await draw(fixture);
  assert.equal(body.getByRole("heading", { level: 1 }).textContent, "Sign in");
  assert.ok(body.getByText("We send a code to your WhatsApp every time."));
  assert.equal(
    (body.getByLabelText("WhatsApp number") as HTMLInputElement).value,
    "082 555 0190",
  );
  assert.equal(send(body).getAttribute("aria-disabled"), null);
});

test("under 9 digits Send my code stays disabled; the 9th digit enables it", async () => {
  const { body, fireEvent, seen } = await draw(emptySignIn());
  const field = body.getByLabelText("WhatsApp number");
  assert.equal(send(body).getAttribute("aria-disabled"), "true");
  for (const typed of ["0", "082 555 01", "+27 82 555", "abc def ghi jkl"]) {
    fireEvent.change(field, { target: { value: typed } });
    assert.equal(
      send(body).getAttribute("aria-disabled"),
      "true",
      `"${typed}" is under 9 digits`,
    );
    fireEvent.click(send(body));
  }
  assert.equal(seen.submitted.length, 0, "taps while disabled send nothing");
  fireEvent.change(field, { target: { value: "82 555 0190" } });
  assert.equal(digitCount("82 555 0190"), 9);
  assert.equal(send(body).getAttribute("aria-disabled"), null);
  fireEvent.change(field, { target: { value: "82 555 019" } });
  assert.equal(
    send(body).getAttribute("aria-disabled"),
    "true",
    "back to 8 digits",
  );
});

test("a submit hands over the number as typed, and the code page then shows that number", async () => {
  const { body, fireEvent, seen } = await draw(emptySignIn());
  fireEvent.change(body.getByLabelText("WhatsApp number"), {
    target: { value: "  082 555 0190 " },
  });
  fireEvent.click(send(body));
  assert.deepEqual(seen.submitted, ["082 555 0190"]);
  assert.equal(numberTyped(seen.vm), "082 555 0190");

  // What the route does with it: ask for the code, then open /sign-in/code with the number the person typed.
  const { SignCodeScreen } = await import("./SignCode.tsx");
  const { render, within } = await testing();
  const code = render(
    <SignCodeScreen vm={freshCodeStep("/sign-in", seen.submitted[0] ?? "")} />,
  );
  assert.ok(
    within(code.container).getByText("We sent it on WhatsApp to 082 555 0190."),
  );
});

test("while the request is on its way Send shows the loading look and a tap does nothing", async () => {
  const { body, fireEvent, seen } = await draw(sendStarted(fixture));
  assert.equal(send(body).getAttribute("aria-busy"), "true");
  fireEvent.click(send(body));
  assert.equal(seen.submitted.length, 0);
  assert.equal(canSendCode(fixture), true);
  assert.equal(canSendCode(sendStarted(fixture)), false);
});

test("a failure has its own sentence, keeps the number, and typing clears it", async () => {
  const { body, fireEvent } = await draw(
    sendFailed(sendStarted(fixture), { status: 429 }),
  );
  assert.ok(body.getByText("Too many codes for now. Try again later."));
  assert.equal(
    (body.getByLabelText("WhatsApp number") as HTMLInputElement).value,
    "082 555 0190",
  );
  assert.equal(
    send(body).getAttribute("aria-busy"),
    null,
    "a failure ends the loading look",
  );
  fireEvent.change(body.getByLabelText("WhatsApp number"), {
    target: { value: "082 555 01" },
  });
  assert.equal(body.queryByRole("alert"), null);
  assert.equal(sendFailed(fixture, { status: 0 }).problem, "network");
  assert.equal(sendFailed(fixture, { status: 500 }).problem, "network");
});

test("a new view model changes the page (nothing is seeded once)", async () => {
  const { render, within } = await testing();
  const { SignInScreen } = await import("./SignIn.tsx");
  const view = render(<SignInScreen vm={fixture} />);
  const body = within(document.body);
  view.rerender(<SignInScreen vm={{ ...fixture, cell: "073 555 0118" }} />);
  assert.equal(
    (body.getByLabelText("WhatsApp number") as HTMLInputElement).value,
    "073 555 0118",
  );
});
