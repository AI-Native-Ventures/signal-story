// Sign in and Enter your code behaviour (client/SignIn, client/Code): the number is sent trimmed and never empty, a
// pasted code fills all six boxes and enables Continue, Backspace goes back a box, only digits are taken, and
// "Send a new code" waits for vm.retryAfterSeconds (a 429 from the server sets it again). The pixels and the exact copy
// are checked by `pnpm -C portals/client test:screens`; this file checks what a picture cannot.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, mock, test } from "node:test";
import { JSDOM } from "jsdom";
import type { CodeVm } from "./Code.vm.ts";
import type { SignInVm } from "./SignIn.vm.ts";

const fixtureDir = path.resolve(
  import.meta.dirname,
  "../../../../ui-refs/fixtures/client",
);
const read = <T,>(name: string): T =>
  JSON.parse(readFileSync(path.join(fixtureDir, `${name}.json`), "utf8"));
const signIn = read<SignInVm>("SignIn");
const code = read<CodeVm>("Code");

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

before(() => {
  Object.assign(globalThis, {
    document: dom.window.document,
    window: dom.window,
    HTMLElement: dom.window.HTMLElement,
    Node: dom.window.Node,
    IS_REACT_ACT_ENVIRONMENT: true,
  });
});

afterEach(async () => {
  mock.timers.reset();
  const { cleanup } = await import("@testing-library/react");
  cleanup();
});

after(() => dom.window.close());

async function tools() {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  return {
    createElement,
    ...rtl,
    SignInScreen: (await import("./SignIn.tsx")).SignInScreen,
    CodeScreen: (await import("./Code.tsx")).CodeScreen,
  };
}

const boxes = () =>
  Array.from(
    document.querySelectorAll<HTMLInputElement>('[role="group"] input'),
  );
const digits = () => boxes().map((box) => box.value);

test("sign in: Send my code sends the trimmed number, and nothing when the field is empty", async () => {
  const { createElement, render, within, fireEvent, SignInScreen } =
    await tools();
  const sent: string[] = [];
  render(
    createElement(SignInScreen, {
      vm: signIn,
      onSend: (phone: string) => sent.push(phone),
    }),
  );
  const body = within(document.body);
  const field = body.getByLabelText("Your WhatsApp number") as HTMLInputElement;
  assert.equal(field.value, "082 555 0142");

  fireEvent.change(field, { target: { value: "  083 111 2233 " } });
  fireEvent.click(body.getByRole("button", { name: "Send my code" }));
  assert.deepEqual(sent, ["083 111 2233"]);

  fireEvent.change(field, { target: { value: "   " } });
  fireEvent.click(body.getByRole("button", { name: "Send my code" }));
  assert.deepEqual(sent, ["083 111 2233"], "a blank number is never sent");
});

test("sign in: a new view model replaces what was typed, and a refused number shows the field error", async () => {
  const { createElement, render, within, fireEvent, SignInScreen } =
    await tools();
  const view = render(createElement(SignInScreen, { vm: signIn }));
  const body = within(document.body);
  const field = () =>
    body.getByLabelText("Your WhatsApp number") as HTMLInputElement;
  fireEvent.change(field(), { target: { value: "0831" } });
  assert.equal(field().value, "0831");
  view.rerender(
    createElement(SignInScreen, {
      vm: { phone: "0831", problem: "phone" as const },
    }),
  );
  assert.equal(field().getAttribute("aria-invalid"), "true");
  assert.ok(body.getByText("Check this number. It looks unfinished."));
  view.rerender(createElement(SignInScreen, { vm: { phone: "071 000 0000" } }));
  assert.equal(field().value, "071 000 0000");
  assert.equal(
    body.queryByText("Check this number. It looks unfinished."),
    null,
  );
});

test("code: pasting 482913 fills the six boxes and enables Continue", async () => {
  const { createElement, render, within, fireEvent, CodeScreen } =
    await tools();
  const continued: string[] = [];
  render(
    createElement(CodeScreen, {
      vm: { ...code, code: "" },
      onContinue: (value: string) => continued.push(value),
    }),
  );
  const body = within(document.body);
  const next = () => body.getByRole("button", { name: "Continue" });
  assert.equal(
    next().getAttribute("aria-disabled"),
    "true",
    "Continue waits for six digits",
  );
  fireEvent.click(next());
  assert.deepEqual(continued, []);

  fireEvent.paste(boxes()[0] as HTMLInputElement, {
    clipboardData: { getData: () => "482913" },
  });
  assert.deepEqual(digits(), ["4", "8", "2", "9", "1", "3"]);
  assert.notEqual(next().getAttribute("aria-disabled"), "true");
  fireEvent.click(next());
  assert.deepEqual(continued, ["482913"]);
});

test("code: Backspace goes back a box, and only digits are taken", async () => {
  const { createElement, render, fireEvent, CodeScreen } = await tools();
  render(createElement(CodeScreen, { vm: code }));
  assert.deepEqual(digits(), ["4", "8", "2", "", "", ""]);

  fireEvent.change(boxes()[3] as HTMLInputElement, { target: { value: "x" } });
  fireEvent.change(boxes()[3] as HTMLInputElement, { target: { value: "-" } });
  assert.deepEqual(
    digits(),
    ["4", "8", "2", "", "", ""],
    "letters and signs are ignored",
  );
  fireEvent.paste(boxes()[3] as HTMLInputElement, {
    clipboardData: { getData: () => "9a7 " },
  });
  assert.deepEqual(
    digits(),
    ["4", "8", "2", "9", "7", ""],
    "a paste keeps its digits only",
  );

  fireEvent.keyDown(boxes()[5] as HTMLInputElement, { key: "Backspace" });
  assert.deepEqual(
    digits(),
    ["4", "8", "2", "9", "", ""],
    "Backspace on an empty box clears the one before",
  );
  assert.equal(
    document.activeElement,
    boxes()[4],
    "and the focus goes back with it",
  );
  fireEvent.keyDown(boxes()[4] as HTMLInputElement, { key: "Backspace" });
  assert.deepEqual(digits(), ["4", "8", "2", "", "", ""]);
  assert.equal(document.activeElement, boxes()[3]);
});

test("code: a refused code draws the error boxes and the screen's words", async () => {
  const { createElement, render, within, CodeScreen } = await tools();
  const view = render(
    createElement(CodeScreen, {
      vm: { ...code, code: "731188", problem: "wrong" },
    }),
  );
  const body = within(document.body);
  assert.ok(body.getByText("That code is not right. Check it and try again."));
  assert.ok(
    boxes().every((box) => box.getAttribute("aria-invalid") === "true"),
  );
  view.rerender(
    createElement(CodeScreen, {
      vm: { ...code, code: "731188", problem: "burned" },
    }),
  );
  assert.ok(
    body.getByText("Too many wrong codes. Send a new code to try again."),
  );
  view.rerender(createElement(CodeScreen, { vm: { ...code, code: "731188" } }));
  assert.equal(body.queryByText(/Too many wrong codes/), null);
});

test("code: Send a new code is disabled while retryAfterSeconds is above 0 and enabled at 0", async () => {
  mock.timers.enable({ apis: ["setInterval"] });
  const { createElement, render, within, fireEvent, act, CodeScreen } =
    await tools();
  let resent = 0;
  const onResend = () => {
    resent += 1;
  };
  const view = render(
    createElement(CodeScreen, {
      vm: { ...code, retryAfterSeconds: 3 },
      onResend,
    }),
  );
  const body = within(document.body);
  const resend = () => body.getByRole("button", { name: /^Send a new code/ });

  assert.equal(resend().getAttribute("aria-disabled"), "true");
  assert.equal(resend().textContent, "Send a new code in 3s");
  fireEvent.click(resend());
  assert.equal(resent, 0, "no click goes through while it waits");

  act(() => mock.timers.tick(1000));
  assert.equal(resend().textContent, "Send a new code in 2s");
  act(() => mock.timers.tick(2000));
  assert.equal(resend().textContent, "Send a new code");
  assert.notEqual(resend().getAttribute("aria-disabled"), "true");
  fireEvent.click(resend());
  assert.equal(resent, 1);

  // The server answered 429 with a wait of 45: the countdown starts again from the view model's number.
  view.rerender(
    createElement(CodeScreen, {
      vm: { ...code, retryAfterSeconds: 45 },
      onResend,
    }),
  );
  assert.equal(resend().getAttribute("aria-disabled"), "true");
  assert.equal(resend().textContent, "Send a new code in 45s");
  fireEvent.click(resend());
  assert.equal(resent, 1);
  act(() => mock.timers.tick(45_000));
  assert.equal(resend().textContent, "Send a new code");
});

test("code: a resend that returns the same retryAfterSeconds restarts the countdown when resendStamp increments", async () => {
  mock.timers.enable({ apis: ["setInterval"] });
  const { createElement, render, within, fireEvent, act, CodeScreen } =
    await tools();
  let resent = 0;
  const onResend = () => {
    resent += 1;
  };
  const view = render(
    createElement(CodeScreen, {
      vm: { ...code, retryAfterSeconds: 30, resendStamp: 1 },
      onResend,
    }),
  );
  const body = within(document.body);
  const resend = () => body.getByRole("button", { name: /^Send a new code/ });

  act(() => mock.timers.tick(30_000));
  assert.equal(resend().textContent, "Send a new code");
  fireEvent.click(resend());
  assert.equal(resent, 1);

  // The server sent a fresh code with the same 30 second wait. The stamp moved, so the wait starts again.
  view.rerender(
    createElement(CodeScreen, {
      vm: { ...code, retryAfterSeconds: 30, resendStamp: 2 },
      onResend,
    }),
  );
  assert.equal(resend().getAttribute("aria-disabled"), "true");
  assert.equal(resend().textContent, "Send a new code in 30s");
  fireEvent.click(resend());
  assert.equal(resent, 1, "no second send goes through while it waits again");
  act(() => mock.timers.tick(1000));
  assert.equal(resend().textContent, "Send a new code in 29s");

  // The same value with the same stamp is not a new send: the countdown carries on, it does not restart.
  act(() => mock.timers.tick(1000));
  view.rerender(
    createElement(CodeScreen, {
      vm: { ...code, retryAfterSeconds: 30, resendStamp: 2 },
      onResend,
    }),
  );
  assert.equal(resend().textContent, "Send a new code in 28s");
});

test("code: with retryAfterSeconds 0 the button is ready at once", async () => {
  const { createElement, render, within, CodeScreen } = await tools();
  render(createElement(CodeScreen, { vm: code }));
  const resend = within(document.body).getByRole("button", {
    name: "Send a new code",
  });
  assert.notEqual(resend.getAttribute("aria-disabled"), "true");
});
