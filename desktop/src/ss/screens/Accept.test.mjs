// P1-T11: interaction tests for the invite accept screen, in jsdom with @testing-library/react. Every test here fails
// when the wiring it names is removed.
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
  const { AcceptScreen } = await import("./Accept.tsx");
  const vm = await import("./Accept.vm.ts");
  return { createElement, ...rtl, AcceptScreen, ...vm };
}

const join = (screen) =>
  screen.getByRole("button", { name: "Join Signal Story" });
const isDisabled = (el) => el.getAttribute("aria-disabled") === "true";

test("the join gate needs a name", async () => {
  const t = await tools();
  t.render(t.createElement(t.AcceptScreen, { vm: load("Accept") }));
  const name = t.screen.getByLabelText("Your name");
  assert.equal(isDisabled(join(t.screen)), false, "the board's name");
  t.fireEvent.change(name, { target: { value: "   " } });
  assert.equal(isDisabled(join(t.screen)), true, "blank");
  t.fireEvent.change(name, { target: { value: "Edmund M." } });
  assert.equal(isDisabled(join(t.screen)), false);
});

test("onSubmit gets the name and the cell as typed, once, and never while the name is blank", async () => {
  const t = await tools();
  const calls = [];
  t.render(
    t.createElement(t.AcceptScreen, {
      vm: load("Accept"),
      onSubmit: (draft) => calls.push(draft),
    }),
  );
  t.fireEvent.change(t.screen.getByLabelText("Your name"), {
    target: { value: "Edmund M." },
  });
  t.fireEvent.change(
    t.screen.getByLabelText("Cell number, for urgent alerts"),
    { target: { value: "072 555 0164" } },
  );
  t.fireEvent.click(join(t.screen));
  assert.deepEqual(calls, [{ name: "Edmund M.", cell: "072 555 0164" }]);

  t.fireEvent.change(t.screen.getByLabelText("Your name"), {
    target: { value: "" },
  });
  t.fireEvent.click(join(t.screen));
  assert.equal(calls.length, 1, "a closed gate never submits");
});

test("the photo circle shows the initials of the name as it is typed", async () => {
  const t = await tools();
  t.render(t.createElement(t.AcceptScreen, { vm: load("Accept") }));
  assert.ok(t.screen.getByText("NM"));
  t.fireEvent.change(t.screen.getByLabelText("Your name"), {
    target: { value: "edmund" },
  });
  assert.ok(t.screen.getByText("E"));
  assert.equal(t.initialsOf("Naledi Mokoena Smith"), "NM");
  assert.equal(t.initialsOf("  "), "");
});

test("Upload a photo calls onUploadPhoto", async () => {
  const t = await tools();
  let uploads = 0;
  t.render(
    t.createElement(t.AcceptScreen, {
      vm: load("Accept"),
      onUploadPhoto: () => {
        uploads += 1;
      },
    }),
  );
  t.fireEvent.click(t.screen.getByText("Upload a photo"));
  assert.equal(uploads, 1);
});

test("the card names who invited you and what you can do, by role", async () => {
  const t = await tools();
  const vm = load("Accept");
  const view = t.render(t.createElement(t.AcceptScreen, { vm }));
  assert.ok(t.screen.getByText("Ada invited you to run Signal Story"));
  assert.ok(t.screen.getByText("Run the day, not money"));
  view.rerender(
    t.createElement(t.AcceptScreen, {
      vm: { ...vm, inviterName: "Edmund", role: "see_money" },
    }),
  );
  assert.ok(t.screen.getByText("Edmund invited you to run Signal Story"));
  assert.ok(t.screen.getByText("See money only"));
});

test("an expired invite shows the expired card and no form", async () => {
  const t = await tools();
  t.render(t.createElement(t.AcceptScreen, { vm: load("AcceptExpired") }));
  assert.ok(t.screen.getByText("This invite has expired"));
  assert.ok(
    t.screen.getByText("Invites work for 7 days. Ask Ada to send a new one."),
  );
  assert.equal(
    t.screen.queryByRole("button", { name: "Join Signal Story" }),
    null,
  );
  assert.equal(t.screen.queryByLabelText("Your name"), null);
});

test("a later view model replaces the form, and the same values in a new object leave typing alone", async () => {
  const t = await tools();
  const vm = load("Accept");
  const element = (v) => t.createElement(t.AcceptScreen, { vm: v });
  const view = t.render(element(vm));
  const name = () => t.screen.getByLabelText("Your name");
  t.fireEvent.change(name(), { target: { value: "Typed by hand" } });
  view.rerender(element({ ...vm }));
  assert.equal(name().value, "Typed by hand");
  view.rerender(element({ ...vm, name: "From the server" }));
  assert.equal(name().value, "From the server");
});

test("a server message shows under the cell field", async () => {
  const t = await tools();
  t.render(
    t.createElement(t.AcceptScreen, {
      vm: {
        ...load("Accept"),
        error: "Use digits, spaces, + - and brackets only.",
      },
    }),
  );
  assert.equal(
    t.screen
      .getByLabelText("Cell number, for urgent alerts")
      .getAttribute("aria-invalid"),
    "true",
  );
});
