// P3-T44 (part 1): the behaviour the brief pins for Settings, Payment provider (admin/SettingsPayfast). The board itself is
// checked pixel for pixel by `pnpm -C desktop test:screens --grep admin/SettingsPayfast`; this file drives the screen in a
// DOM: the two method switches and what Save sends, the test payment and Reconnect buttons, the read-only failure rules and
// the placeholders that stay as they are.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import { after, afterEach, before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { JSDOM } from "jsdom";

const here = path.dirname(fileURLToPath(import.meta.url));
const fixture = JSON.parse(
  readFileSync(
    path.resolve(
      here,
      "../../../../ui-refs/fixtures/admin/SettingsPayfast.json",
    ),
    "utf8",
  ),
);

const dom = new JSDOM("<!doctype html><html><body></body></html>", {
  url: "http://localhost",
});

let rtl;
let React;
let SettingsPayfastScreen;
let SettingsSaveError;

before(async () => {
  Object.assign(globalThis, {
    document: dom.window.document,
    HTMLElement: dom.window.HTMLElement,
    IS_REACT_ACT_ENVIRONMENT: true,
    window: dom.window,
  });
  rtl = await import("@testing-library/react");
  React = await import("react");
  ({ SettingsPayfastScreen } = await import("./SettingsPayfast.tsx"));
  ({ SettingsSaveError } = await import("./settingsSave.ts"));
});

afterEach(() => rtl.cleanup());
after(() => dom.window.close());

const calm = { ...fixture, unsaved: false };
const screen = (props = {}, vm = calm) =>
  rtl.render(React.createElement(SettingsPayfastScreen, { vm, ...props }));

const BAR = "You have changes that are not saved.";
const click = (el) =>
  rtl.act(async () => {
    rtl.fireEvent.click(el);
  });
const absent = (found, message) =>
  assert.ok(found === null, message ?? "expected no element");
const deferred = () => {
  let resolve;
  let reject;
  const promise = new Promise((a, b) => {
    resolve = a;
    reject = b;
  });
  return { promise, resolve, reject };
};
const quietly = async (run) => {
  const log = console.error;
  console.error = () => {};
  try {
    await run();
  } finally {
    console.error = log;
  }
};
const card = (view) =>
  view.getByRole("switch", { name: "Card payments on or off" });
const debit = (view) =>
  view.getByRole("switch", { name: "Debit orders on or off" });

test("the board's words are drawn from the model, placeholders unchanged", () => {
  const view = screen();
  assert.ok(view.getByText("Connected"));
  assert.ok(view.getByText("Shared with Signal Story, ID ending 2291"));
  assert.ok(view.getByText("A reference starting SS"));
  assert.ok(view.getByText("[PAYOUT TIMING]"), "the placeholder is kept");
  assert.ok(view.getByText("2 minutes ago"));
  assert.ok(view.getByText("Test a R5 payment"));
  assert.ok(view.getByText("Reconnect"));
  assert.equal(card(view).getAttribute("aria-checked"), "true");
  assert.equal(debit(view).getAttribute("aria-checked"), "true");
  assert.equal(view.getAllByText("On").length, 2);
});

test("the connection badge follows the model", () => {
  const view = screen({}, { ...calm, connection: "needs-attention" });
  assert.ok(view.getByText("Needs attention"));
  absent(view.queryByText("Connected"));
});

test("toggling Debit orders off and saving sends payfast.debit_order_enabled = false and nothing else", async () => {
  const saves = [];
  const view = screen({ onSave: (patch) => saves.push(patch) });
  absent(view.queryByText(BAR));
  rtl.fireEvent.click(debit(view));
  assert.equal(debit(view).getAttribute("aria-checked"), "false");
  assert.ok(view.getByText(BAR));
  assert.deepEqual(
    view.getAllByText(/^(On|Off)$/).map((el) => el.textContent),
    ["On", "Off"],
    "the word on the row follows the switch",
  );
  await click(view.getByText("Save changes"));
  assert.deepEqual(saves, [{ "payfast.debit_order_enabled": false }]);
  absent(view.queryByText(BAR));
});

test("a click on the word On is a click on its switch", () => {
  const view = screen();
  const words = view.getAllByText("On");
  rtl.fireEvent.click(words[0]);
  assert.equal(card(view).getAttribute("aria-checked"), "false");
  assert.equal(debit(view).getAttribute("aria-checked"), "true");
  rtl.fireEvent.click(view.getByText("Off"));
  assert.equal(card(view).getAttribute("aria-checked"), "true");
  absent(view.queryByText(BAR), "back to the saved value hides the bar");
});

test("Undo puts both switches back and hides the bar", () => {
  let undos = 0;
  const view = screen({ onUndo: () => undos++ });
  rtl.fireEvent.click(card(view));
  rtl.fireEvent.click(debit(view));
  rtl.fireEvent.click(view.getByText("Undo"));
  assert.equal(undos, 1);
  assert.equal(card(view).getAttribute("aria-checked"), "true");
  assert.equal(debit(view).getAttribute("aria-checked"), "true");
  absent(view.queryByText(BAR));
});

test("both switches changed send both keys", async () => {
  const saves = [];
  const view = screen({ onSave: (patch) => saves.push(patch) });
  rtl.fireEvent.click(card(view));
  rtl.fireEvent.click(debit(view));
  await click(view.getByText("Save changes"));
  assert.deepEqual(saves, [
    { "payfast.card_enabled": false, "payfast.debit_order_enabled": false },
  ]);
});

test("the board state shows the bar on first paint, and Save with nothing changed sends nothing", async () => {
  const saves = [];
  const view = screen({ onSave: (patch) => saves.push(patch) }, fixture);
  assert.ok(view.getByText(BAR));
  await click(view.getByText("Save changes"));
  assert.deepEqual(saves, []);
  absent(view.queryByText(BAR));
});

test("a 403 shows the error banner, a server message shows in the bar, anything else the generic line", async () => {
  const view = screen({
    onSave: async () => {
      throw Object.assign(new Error("forbidden"), { status: 403 });
    },
  });
  rtl.fireEvent.click(debit(view));
  await quietly(() => click(view.getByText("Save changes")));
  assert.ok(view.getByText("Your role cannot change payment settings."));
  absent(view.queryByText("Your changes were not saved. Try again."));
  rtl.fireEvent.click(debit(view));
  absent(view.queryByText("Your role cannot change payment settings."));
  view.unmount();

  const refused = screen({
    onSave: async () => {
      throw new SettingsSaveError({
        "payfast.card_enabled": "Keep one way to pay switched on.",
      });
    },
  });
  rtl.fireEvent.click(card(refused));
  await quietly(() => click(refused.getByText("Save changes")));
  assert.ok(refused.getByText("Keep one way to pay switched on."));
  refused.unmount();

  const broken = screen({
    onSave: async () => {
      throw new Error("network");
    },
  });
  rtl.fireEvent.click(card(broken));
  await quietly(() => click(broken.getByText("Save changes")));
  assert.ok(broken.getByText("Your changes were not saved. Try again."));
});

test("Test a R5 payment calls once, shows the loading state until it settles, and says so when it fails", async () => {
  let calls = 0;
  const gate = deferred();
  const view = screen({
    onTestPayment: () => {
      calls++;
      return gate.promise;
    },
  });
  const button = view.getByRole("button", { name: "Test a R5 payment" });
  assert.equal(button.getAttribute("aria-busy"), null);
  await click(button);
  await click(button);
  assert.equal(calls, 1, "the second click is ignored");
  assert.equal(button.getAttribute("aria-busy"), "true");
  await quietly(() =>
    rtl.act(async () => {
      gate.reject(new Error("no"));
    }),
  );
  assert.equal(button.getAttribute("aria-busy"), null);
  assert.ok(view.getByText("The test payment did not go through. Try again."));
  const again = deferred();
  view.rerender(
    React.createElement(SettingsPayfastScreen, {
      vm: calm,
      onTestPayment: () => again.promise,
    }),
  );
  await click(button);
  await rtl.act(async () => {
    again.resolve();
  });
  absent(
    view.queryByText("The test payment did not go through. Try again."),
    "the next attempt clears the failure",
  );
});

test("Reconnect calls once, shows the loading state, and says so when it fails", async () => {
  let calls = 0;
  const gate = deferred();
  const view = screen({
    onReconnect: () => {
      calls++;
      return gate.promise;
    },
  });
  const button = view.getByRole("button", { name: "Reconnect" });
  await click(button);
  await click(button);
  assert.equal(calls, 1);
  assert.equal(button.getAttribute("aria-busy"), "true");
  await quietly(() =>
    rtl.act(async () => {
      gate.reject(new Error("no"));
    }),
  );
  assert.ok(view.getByText("PayFast could not be reconnected. Try again."));
});

test("the failed-payment timers show the stored values and take no edit", () => {
  const saves = [];
  const view = screen({ onSave: (patch) => saves.push(patch) });
  const retry = view.getByLabelText("Try again after, days");
  assert.equal(retry.value, "1, 3, 7");
  assert.equal(
    view.getByLabelText("Pause the website after, days").value,
    "14",
  );
  assert.equal(
    view.getByLabelText("Take the website down after, days").value,
    "30",
  );
  assert.equal(retry.readOnly, true);
  rtl.fireEvent.change(retry, { target: { value: "2" } });
  assert.equal(retry.value, "1, 3, 7");
  const tell = view.getByRole("switch", {
    name: "Tell the client on WhatsApp each time",
  });
  assert.equal(tell.getAttribute("aria-readonly"), "true");
  rtl.fireEvent.click(tell);
  assert.equal(tell.getAttribute("aria-checked"), "true");
  absent(view.queryByText(BAR), "no edit was made");
});

test("the last message reads in minutes, hours and days, and says when there has been none", () => {
  const words = (seconds) => {
    const view = screen({}, { ...calm, lastMessageAgoSeconds: seconds });
    const text = view.container.textContent;
    view.unmount();
    return text;
  };
  assert.match(words(null), /No message yet/);
  assert.match(words(20), /Just now/);
  assert.match(words(60), /1 minute ago/);
  assert.match(words(59 * 60), /59 minutes ago/);
  assert.match(words(3600), /1 hour ago/);
  assert.match(words(5 * 3600), /5 hours ago/);
  assert.match(words(86400), /1 day ago/);
  assert.match(words(3 * 86400), /3 days ago/);
});

test("draft follows the saved settings: a live message time keeps an edit, new saved settings replace it", () => {
  const view = screen();
  rtl.fireEvent.click(debit(view));
  view.rerender(
    React.createElement(SettingsPayfastScreen, {
      vm: { ...calm, lastMessageAgoSeconds: 5, needsCount: 9 },
    }),
  );
  assert.equal(debit(view).getAttribute("aria-checked"), "false");
  assert.ok(view.getByText(BAR));
  assert.ok(view.getByText("Just now"), "the live figure is shown");
  view.rerender(
    React.createElement(SettingsPayfastScreen, {
      vm: { ...calm, debitOrderEnabled: false },
    }),
  );
  assert.equal(debit(view).getAttribute("aria-checked"), "false");
  absent(view.queryByText(BAR));
});

test("no copy carries an em-dash", () => {
  const view = screen();
  assert.ok(!view.container.textContent.includes(String.fromCharCode(0x2014)));
});
