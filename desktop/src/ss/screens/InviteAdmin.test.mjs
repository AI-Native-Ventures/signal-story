// P1-T11: interaction tests for the Invite a person dialog, in jsdom with @testing-library/react. Every test here
// fails when the wiring it names is removed.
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
  const { InviteAdminScreen } = await import("./InviteAdmin.tsx");
  const vm = await import("./InviteAdmin.vm.ts");
  return { createElement, ...rtl, InviteAdminScreen, ...vm };
}

const send = (screen) =>
  screen.getByRole("button", { name: "Send the invite" });
const isDisabled = (el) => el.getAttribute("aria-disabled") === "true";

test("the send gate follows the email: empty and not-an-email close it, an address opens it", async () => {
  const t = await tools();
  t.render(t.createElement(t.InviteAdminScreen, { vm: load("InviteAdmin") }));
  const email = t.screen.getByLabelText("Work email");
  const type = (value) => t.fireEvent.change(email, { target: { value } });
  assert.equal(isDisabled(send(t.screen)), false, "the board's address");
  type("");
  assert.equal(isDisabled(send(t.screen)), true, "empty");
  type("naledi");
  assert.equal(isDisabled(send(t.screen)), true, "no at sign");
  type("naledi@example");
  assert.equal(isDisabled(send(t.screen)), true, "no dot in the domain");
  type("na ledi@example.com");
  assert.equal(isDisabled(send(t.screen)), true, "a space");
  type(" naledi@example.com ");
  assert.equal(isDisabled(send(t.screen)), false, "trimmed address");
});

test("onSubmit gets the exact draft once, and never while the gate is closed", async () => {
  const t = await tools();
  const calls = [];
  t.render(
    t.createElement(t.InviteAdminScreen, {
      vm: load("InviteAdmin"),
      onSubmit: (draft) => calls.push(draft),
    }),
  );
  t.fireEvent.change(t.screen.getByLabelText("Name"), {
    target: { value: "Edmund M." },
  });
  t.fireEvent.change(t.screen.getByLabelText("Work email"), {
    target: { value: "edmund@example.test" },
  });
  t.fireEvent.click(t.screen.getByRole("button", { name: "See money only" }));
  t.fireEvent.change(t.screen.getByLabelText("Days until the invite expires"), {
    target: { value: "7" },
  });
  t.fireEvent.click(send(t.screen));
  assert.deepEqual(calls, [
    {
      name: "Edmund M.",
      email: "edmund@example.test",
      role: "see_money",
      expireDays: "7",
    },
  ]);

  t.fireEvent.change(t.screen.getByLabelText("Work email"), {
    target: { value: "" },
  });
  t.fireEvent.click(send(t.screen));
  assert.equal(calls.length, 1, "a closed gate never submits");
});

test("exactly one role is picked, a click moves it, and clicking the picked one keeps it", async () => {
  const t = await tools();
  t.render(t.createElement(t.InviteAdminScreen, { vm: load("InviteAdmin") }));
  const pill = (name) => t.screen.getByRole("button", { name });
  const pressed = () =>
    ["Everything", "Run the day, not money", "See money only"].filter(
      (name) => pill(name).getAttribute("aria-pressed") === "true",
    );
  assert.deepEqual(pressed(), ["Run the day, not money"]);
  t.fireEvent.click(pill("Everything"));
  assert.deepEqual(pressed(), ["Everything"]);
  t.fireEvent.click(pill("Everything"));
  assert.deepEqual(pressed(), ["Everything"], "not toggled off");
  t.fireEvent.click(pill("See money only"));
  assert.deepEqual(pressed(), ["See money only"]);
});

test("the two switches show what the picked role allows, follow the role, and cannot be changed", async () => {
  const t = await tools();
  t.render(t.createElement(t.InviteAdminScreen, { vm: load("InviteAdmin") }));
  const approve = () =>
    t.screen.getByRole("switch", {
      name: "Can approve the daily list of offers",
    });
  const instructions = () =>
    t.screen.getByRole("switch", { name: "Can change agent instructions" });
  const shown = () => [
    approve().getAttribute("aria-checked"),
    instructions().getAttribute("aria-checked"),
  ];
  assert.deepEqual(shown(), ["true", "false"], "run the day");
  t.fireEvent.click(t.screen.getByRole("button", { name: "Everything" }));
  assert.deepEqual(shown(), ["true", "true"], "everything");
  t.fireEvent.click(t.screen.getByRole("button", { name: "See money only" }));
  assert.deepEqual(shown(), ["false", "false"], "see money only");

  // A click or Space on a switch changes nothing.
  t.fireEvent.click(approve());
  t.fireEvent.click(instructions());
  t.fireEvent.keyDown(approve(), { key: " " });
  assert.deepEqual(shown(), ["false", "false"], "read only");
  assert.equal(approve().getAttribute("aria-readonly"), "true");
  assert.equal(instructions().getAttribute("aria-readonly"), "true");
  t.fireEvent.click(t.screen.getByRole("button", { name: "Everything" }));
  t.fireEvent.click(approve());
  assert.deepEqual(shown(), ["true", "true"], "still follows the role");
});

test("the days gate: 1 to 30 whole days open it, anything else closes it and says why", async () => {
  const t = await tools();
  t.render(t.createElement(t.InviteAdminScreen, { vm: load("InviteAdmin") }));
  const days = t.screen.getByLabelText("Days until the invite expires");
  const type = (value) => t.fireEvent.change(days, { target: { value } });
  const open = () => !isDisabled(send(t.screen));
  const message = "Use a whole number from 1 to 30.";
  assert.equal(open(), true, "the board's 3");
  assert.equal(t.screen.queryByText(message), null);
  for (const good of ["1", "7", "30"]) {
    type(good);
    assert.equal(open(), true, good);
  }
  for (const bad of ["", "0", "31", "100", "3.5", "-2", "abc"]) {
    type(bad);
    assert.equal(open(), false, `"${bad}"`);
    assert.ok(t.screen.getByText(message), `"${bad}" says why`);
  }
});

test("the send gate needs a name: empty or blank closes it, a name opens it", async () => {
  const t = await tools();
  t.render(t.createElement(t.InviteAdminScreen, { vm: load("InviteAdmin") }));
  const name = t.screen.getByLabelText("Name");
  const type = (value) => t.fireEvent.change(name, { target: { value } });
  assert.equal(isDisabled(send(t.screen)), false, "the board's name");
  type("");
  assert.equal(isDisabled(send(t.screen)), true, "empty");
  type("   ");
  assert.equal(isDisabled(send(t.screen)), true, "blank");
  type(" Ada ");
  assert.equal(isDisabled(send(t.screen)), false, "a name");
  assert.equal(t.canSend({ ...load("InviteAdmin"), name: " " }), false);
});

test("a name message from the server shows under the name", async () => {
  const t = await tools();
  t.render(
    t.createElement(t.InviteAdminScreen, {
      vm: {
        ...load("InviteAdmin"),
        nameError: "Use a name of 1 to 100 characters.",
      },
    }),
  );
  const name = t.screen.getByLabelText("Name");
  assert.equal(name.getAttribute("aria-invalid"), "true");
  assert.ok(t.screen.getByText("Use a name of 1 to 100 characters."));
  const email = t.screen.getByLabelText("Work email");
  assert.notEqual(email.getAttribute("aria-invalid"), "true");
});

test("Cancel calls onCancel on a plain left click only, and keeps its link", async () => {
  const t = await tools();
  let cancelled = 0;
  t.render(
    t.createElement(t.InviteAdminScreen, {
      vm: load("InviteAdmin"),
      onCancel: () => {
        cancelled += 1;
      },
    }),
  );
  const cancel = t.screen.getByRole("link", { name: "Cancel" });
  assert.equal(cancel.getAttribute("href"), "#cancel");
  t.fireEvent.click(cancel, { button: 1 });
  t.fireEvent.click(cancel, { ctrlKey: true });
  t.fireEvent.click(cancel, { metaKey: true });
  assert.equal(cancelled, 0, "a middle click or a modifier opens the link");
  t.fireEvent.click(cancel);
  assert.equal(cancelled, 1, "a plain left click");
});

test("a message from the server shows under the email", async () => {
  const t = await tools();
  t.render(
    t.createElement(t.InviteAdminScreen, {
      vm: {
        ...load("InviteAdmin"),
        emailError: "That person is already an admin.",
      },
    }),
  );
  const email = t.screen.getByLabelText("Work email");
  assert.equal(email.getAttribute("aria-invalid"), "true");
  assert.ok(t.screen.getByText("That person is already an admin."));
});

test("a later view model replaces the form, and the same values in a new object leave typing alone", async () => {
  const t = await tools();
  const vm = load("InviteAdmin");
  const element = (v) => t.createElement(t.InviteAdminScreen, { vm: v });
  const view = t.render(element(vm));
  const email = () => t.screen.getByLabelText("Work email");
  t.fireEvent.change(email(), { target: { value: "typed@example.test" } });
  view.rerender(element({ ...vm }));
  assert.equal(email().value, "typed@example.test", "typing is kept");
  view.rerender(
    element({ ...vm, email: "new@example.test", role: "everything" }),
  );
  assert.equal(email().value, "new@example.test", "the new view model wins");
  assert.equal(
    t.screen
      .getByRole("button", { name: "Everything" })
      .getAttribute("aria-pressed"),
    "true",
  );
});

test("the helpers: email shape and the days number", async () => {
  const t = await tools();
  assert.equal(t.looksLikeEmail("a@b.co"), true);
  assert.equal(t.looksLikeEmail("a@b"), false);
  assert.equal(t.looksLikeEmail("a b@c.de"), false);
  assert.equal(t.parseDays("3"), 3);
  assert.equal(t.parseDays(" 12 "), 12);
  assert.equal(t.parseDays(""), null);
  assert.equal(t.parseDays("3.5"), null);
  assert.equal(t.parseDays("1000"), null);
  assert.equal(t.parseDays("0"), null);
  assert.equal(t.parseDays("31"), null);
  assert.equal(t.parseDays("30"), 30);
  assert.equal(t.parseDays("1"), 1);
});
