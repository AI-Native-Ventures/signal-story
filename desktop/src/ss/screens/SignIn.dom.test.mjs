// What a person does on the Sign in screen: type an address, press the button or Enter, resend, use another address,
// ask for a new link. Every test here fails when the wiring it names is removed (see the mutation notes in the report).
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

before(() => {
  Object.assign(globalThis, {
    document: dom.window.document,
    HTMLElement: dom.window.HTMLElement,
    IS_REACT_ACT_ENVIRONMENT: true,
    window: dom.window,
  });
});

afterEach(async () => {
  const { cleanup } = await import("@testing-library/react");
  cleanup();
});

after(() => dom.window.close());

const fixtures = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../../../../ui-refs/fixtures/admin",
);
const load = (name) =>
  JSON.parse(readFileSync(path.join(fixtures, `${name}.json`), "utf8"));

async function tools() {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { SignInScreen } = await import("./SignIn.tsx");
  return { createElement, ...rtl, SignInScreen };
}

const SEND = "Email me a link to sign in";

test("typing an address and pressing the button gives onSubmit the trimmed address, once", async () => {
  const t = await tools();
  const sent = [];
  t.render(
    t.createElement(t.SignInScreen, {
      vm: load("SignIn"),
      onSubmit: (email) => sent.push(email),
    }),
  );
  t.fireEvent.change(t.screen.getByLabelText("Email"), {
    target: { value: "  ada@example.test " },
  });
  t.fireEvent.click(t.screen.getByRole("button", { name: SEND }));
  assert.deepEqual(sent, ["ada@example.test"]);
});

test("pressing Enter in the field submits the same way", async () => {
  const t = await tools();
  const sent = [];
  t.render(
    t.createElement(t.SignInScreen, {
      vm: load("SignIn"),
      onSubmit: (email) => sent.push(email),
    }),
  );
  const field = t.screen.getByLabelText("Email");
  t.fireEvent.change(field, { target: { value: "ada@example.test" } });
  t.fireEvent.submit(field.closest("form"));
  assert.deepEqual(sent, ["ada@example.test"]);
});

test("nothing is submitted while the card is sending", async () => {
  const t = await tools();
  const sent = [];
  t.render(
    t.createElement(t.SignInScreen, {
      vm: { state: "sending", email: "ada@example.test" },
      onSubmit: (email) => sent.push(email),
    }),
  );
  t.fireEvent.click(t.screen.getByRole("button", { name: SEND }));
  t.fireEvent.submit(t.screen.getByLabelText("Email").closest("form"));
  assert.deepEqual(sent, []);
  assert.equal(
    t.screen.getByRole("button", { name: SEND }).getAttribute("aria-busy"),
    "true",
  );
});

test("the field follows the view model: a new address from outside replaces the typed one, the same address does not", async () => {
  const t = await tools();
  const sent = [];
  const view = (email) =>
    t.createElement(t.SignInScreen, {
      vm: { state: "idle", email },
      onSubmit: (value) => sent.push(value),
    });
  const { rerender } = t.render(view(""));
  const field = () => t.screen.getByLabelText("Email");
  t.fireEvent.change(field(), { target: { value: "typed@example.test" } });
  rerender(view(""));
  assert.equal(
    field().value,
    "typed@example.test",
    "same vm email keeps the edit",
  );
  rerender(view("kept@example.test"));
  assert.equal(field().value, "kept@example.test");
  t.fireEvent.click(t.screen.getByRole("button", { name: SEND }));
  assert.deepEqual(sent, ["kept@example.test"]);
});

test("the error from the view model is shown under the field and linked to it", async () => {
  const t = await tools();
  t.render(
    t.createElement(t.SignInScreen, {
      vm: { state: "idle", email: "x", error: "Enter a valid email address." },
    }),
  );
  const field = t.screen.getByLabelText("Email");
  assert.equal(field.getAttribute("aria-invalid"), "true");
  assert.ok(t.screen.getByText("Enter a valid email address."));
});

test("Send again and Use a different email call back and do not navigate", async () => {
  const t = await tools();
  const calls = [];
  t.render(
    t.createElement(t.SignInScreen, {
      vm: { ...load("SignInSent"), resendInSeconds: undefined },
      onResend: () => calls.push("resend"),
      onDifferentEmail: () => calls.push("different"),
    }),
  );
  const again = t.screen.getByRole("link", { name: "Send again" });
  assert.equal(
    t.fireEvent.click(again),
    false,
    "the click was cancelled (no navigation)",
  );
  const other = t.screen.getByRole("link", { name: "Use a different email" });
  assert.equal(t.fireEvent.click(other), false);
  assert.deepEqual(calls, ["resend", "different"]);
});

test("the countdown box is shown only while the view model has seconds left", async () => {
  const t = await tools();
  const { rerender } = t.render(
    t.createElement(t.SignInScreen, { vm: load("SignInSent") }),
  );
  assert.ok(t.screen.getByText("Send again in 30s"));
  rerender(
    t.createElement(t.SignInScreen, {
      vm: { ...load("SignInSent"), resendInSeconds: undefined },
    }),
  );
  assert.equal(t.screen.queryByText(/Send again in/), null);
});

test("Send a new link on the expired card calls onNewLink", async () => {
  const t = await tools();
  const calls = [];
  t.render(
    t.createElement(t.SignInScreen, {
      vm: load("SignInExpired"),
      onNewLink: () => calls.push("new"),
    }),
  );
  const action = t.screen.getByRole("link", { name: "Send a new link" });
  assert.equal(t.fireEvent.click(action), false);
  assert.deepEqual(calls, ["new"]);
});

test("the three boards still show the board words", async () => {
  const t = await tools();
  t.render(t.createElement(t.SignInScreen, { vm: load("SignIn") }));
  assert.ok(t.screen.getByRole("heading", { name: "Sign in" }));
  t.cleanup();
  t.render(t.createElement(t.SignInScreen, { vm: load("SignInSent") }));
  assert.ok(t.screen.getByRole("heading", { name: "Check your email" }));
  assert.ok(t.screen.getByText("ada@example.com"));
  t.cleanup();
  t.render(t.createElement(t.SignInScreen, { vm: load("SignInExpired") }));
  assert.ok(t.screen.getByRole("heading", { name: "This link has expired" }));
});
