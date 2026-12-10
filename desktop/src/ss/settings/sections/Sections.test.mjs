// P4-T17: the three section components. "When a payment fails" and "Posts we put up for clients" are drawn here inside
// the real Rules frame (the board crops are pixel checked by `pnpm -C desktop test:screens --grep admin/SettingsRules`);
// Billing is drawn inside a small frame of the test's own, because the Commission and billing frame (P5-T20) is not on this
// branch. Each test drives the section the way a person does and checks the patch and the writes one Save makes.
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

const here = path.dirname(fileURLToPath(import.meta.url));
const rulesFixture = () =>
  JSON.parse(
    readFileSync(
      path.resolve(
        here,
        "../../../../../ui-refs/fixtures/admin/SettingsRules.json",
      ),
      "utf8",
    ),
  );

const flush = () => new Promise((resolve) => setTimeout(resolve, 0));
const press = (t, element) =>
  t.act(async () => {
    t.fireEvent.click(element);
    await flush();
  });
const field = (t, name) => t.screen.getByRole("textbox", { name });
const type = (t, name, value) =>
  t.fireEvent.change(field(t, name), { target: { value } });
const saveButton = (t) =>
  t.screen.getByRole("button", { name: "Save changes" });
const bar = (t) => t.screen.queryByText("You have changes that are not saved.");

async function showRules(over = {}, props = {}) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { RulesTimersScreen } = await import("../rules/RulesTimersScreen.tsx");
  const vm = { ...rulesFixture(), unsaved: false, ...over };
  const make = (p) => createElement(RulesTimersScreen, { vm, ...props, ...p });
  const view = rtl.render(make({}));
  return {
    ...rtl,
    view,
    rerender: (p, next) =>
      view.rerender(
        next
          ? createElement(RulesTimersScreen, { vm: next, ...props, ...p })
          : make(p),
      ),
  };
}

// ---- When a payment fails -------------------------------------------------------------------------------------------

test("payment_failure_section: the days as drawn, and the list a server sends as '1, 3, 7'", async () => {
  const t = await showRules();
  assert.equal(field(t, "Days until the card is tried again").value, "3");
  assert.equal(field(t, "Days until someone calls").value, "7");
  assert.equal(field(t, "Days until the website pauses").value, "14");
  assert.equal(field(t, "Days until the website comes down").value, "30");
  t.cleanup();
  const vm = rulesFixture();
  vm.paymentFails.retryDays = [1, 3, 7];
  const listed = await showRules({ paymentFails: vm.paymentFails });
  assert.equal(
    field(listed, "Days until the card is tried again").value,
    "1, 3, 7",
  );
});

test("typing '2, 5' in the retry days makes billing.retry_days [2, 5] the one pending write", async () => {
  const { paymentFailureWrites } = await import("./PaymentFailureSection.tsx");
  const saved = [];
  const t = await showRules({}, { onSave: (patch) => saved.push(patch) });
  assert.ok(!bar(t));
  type(t, "Days until the card is tried again", "2, 5");
  assert.ok(bar(t));
  await press(t, saveButton(t));
  assert.deepEqual(saved, [{ paymentFails: { retryDays: [2, 5] } }]);
  assert.deepEqual(paymentFailureWrites(saved[0].paymentFails), [
    { key: "billing.retry_days", value: [2, 5] },
  ]);
});

test("each step is its own key: call_day, pause_day and takedown_day", async () => {
  const { paymentFailureWrites } = await import("./PaymentFailureSection.tsx");
  const saved = [];
  const t = await showRules({}, { onSave: (patch) => saved.push(patch) });
  type(t, "Days until someone calls", "8");
  type(t, "Days until the website pauses", "15");
  type(t, "Days until the website comes down", "31");
  await press(t, saveButton(t));
  assert.deepEqual(saved[0].paymentFails, {
    callDays: 8,
    pauseDays: 15,
    downDays: 31,
  });
  assert.deepEqual(paymentFailureWrites(saved[0].paymentFails), [
    { key: "billing.call_day", value: 8 },
    { key: "billing.pause_day", value: 15 },
    { key: "billing.takedown_day", value: 31 },
  ]);
});

test("the steps must come one after the other, and the retry days in order", async () => {
  const saved = [];
  const t = await showRules({}, { onSave: (patch) => saved.push(patch) });
  type(t, "Days until the website pauses", "5");
  assert.ok(t.screen.getByText("Must come after the step before it."));
  await press(t, saveButton(t));
  assert.deepEqual(saved, [], "nothing is sent with an error showing");
  type(t, "Days until the website pauses", "14");
  type(t, "Days until the card is tried again", "3, 3");
  assert.ok(
    t.screen.getByText("Put the days in order, smallest first, none twice."),
  );
  type(t, "Days until the card is tried again", "5, 2");
  assert.ok(
    t.screen.getByText("Put the days in order, smallest first, none twice."),
  );
  type(t, "Days until the card is tried again", "soon");
  assert.ok(
    t.screen.getByText(
      "Write whole days from 1 to 365, separated by commas, like 1, 3, 7.",
    ),
  );
  type(t, "Days until the website comes down", "x");
  assert.ok(t.screen.getByText("Use numbers only"));
  await press(t, saveButton(t));
  assert.deepEqual(saved, []);
});

test("the same list typed another way is not a change; Undo puts the days back", async () => {
  const vm = rulesFixture();
  vm.paymentFails.retryDays = [1, 3, 7];
  const saved = [];
  const t = await showRules(
    { paymentFails: vm.paymentFails },
    { onSave: (patch) => saved.push(patch) },
  );
  type(t, "Days until the card is tried again", "1,3,7");
  await press(t, saveButton(t));
  assert.deepEqual(saved, []);
  type(t, "Days until someone calls", "9");
  t.fireEvent.click(t.screen.getByRole("button", { name: "Undo" }));
  assert.equal(field(t, "Days until someone calls").value, "7");
  assert.ok(!bar(t));
});

test("a refusal naming a step keeps every edit and shows the server's words under it", async () => {
  const { SettingsSaveError } = await import("../../screens/settingsSave.ts");
  const t = await showRules(
    {},
    {
      onSave: async () => {
        throw new SettingsSaveError({
          callDays: "Calls start after the last retry",
        });
      },
    },
  );
  type(t, "Days until someone calls", "2");
  await press(t, saveButton(t));
  assert.ok(t.screen.getByText("Calls start after the last retry"));
  assert.equal(field(t, "Days until someone calls").value, "2");
  assert.ok(bar(t));
});

// ---- Posts we put up for clients ------------------------------------------------------------------------------------

const POST = "Post on the day unless the client says stop";
const APPROVE = "Clients can switch to approve every post first";

test("posts_policy_section: both switches on as drawn, each a real switch", async () => {
  const t = await showRules();
  for (const name of [POST, APPROVE]) {
    const s = t.screen.getByRole("switch", { name });
    assert.equal(s.getAttribute("aria-checked"), "true", name);
    assert.equal(s.getAttribute("aria-readonly"), null, name);
  }
});

test("a switch is one key: post_on_day_default, client_can_require_ok", async () => {
  const { postsPolicyWrites } = await import("./PostsPolicySection.tsx");
  const saved = [];
  const t = await showRules({}, { onSave: (patch) => saved.push(patch) });
  t.fireEvent.click(t.screen.getByRole("switch", { name: POST }));
  assert.ok(bar(t));
  await press(t, saveButton(t));
  assert.deepEqual(saved, [{ posts: { postOnTheDay: false } }]);
  assert.deepEqual(postsPolicyWrites(saved[0].posts), [
    { key: "posts.post_on_day_default", value: false },
  ]);
  t.fireEvent.click(t.screen.getByRole("switch", { name: APPROVE }));
  await press(t, saveButton(t));
  assert.deepEqual(saved[1], { posts: { clientsCanApproveFirst: false } });
  assert.deepEqual(postsPolicyWrites(saved[1].posts), [
    { key: "posts.client_can_require_ok", value: false },
  ]);
});

test("a switch flipped back is no change, and Undo restores it", async () => {
  const t = await showRules();
  const s = t.screen.getByRole("switch", { name: APPROVE });
  t.fireEvent.click(s);
  assert.ok(bar(t));
  t.fireEvent.click(s);
  assert.ok(!bar(t));
  t.fireEvent.click(s);
  t.fireEvent.click(t.screen.getByRole("button", { name: "Undo" }));
  assert.equal(s.getAttribute("aria-checked"), "true");
});

// ---- Billing --------------------------------------------------------------------------------------------------------

const BILLING = {
  cycleDay: 25,
  firstPaymentPartMonth: true,
  entrepreneurPayDay: 0,
};

/** The Commission and billing frame is Phase 5's. This stands in for it: it draws the card, the bar and one Save. */
async function showBilling(onSave, billing = BILLING) {
  const { createElement } = await import("react");
  const rtl = await import("@testing-library/react");
  const { useBillingSection } = await import("./BillingSection.tsx");
  function Frame() {
    const section = useBillingSection({ vm: { billing } });
    return createElement(
      "section",
      { "aria-label": section.title },
      createElement("h2", null, section.title),
      section.render(),
      section.dirty()
        ? createElement("p", null, "You have changes that are not saved.")
        : null,
      createElement(
        "button",
        {
          type: "button",
          onClick: async () => {
            let patch;
            try {
              patch = section.save();
            } catch {
              return;
            }
            try {
              await onSave(patch);
              section.settle();
            } catch (error) {
              section.refuse(error);
            }
          },
        },
        "Save changes",
      ),
      createElement(
        "button",
        { type: "button", onClick: section.undo },
        "Undo",
      ),
    );
  }
  rtl.render(createElement(Frame));
  return rtl;
}

test("billing_section: the day everyone pays, the part-month switch and the entrepreneurs' pay day as drawn", async () => {
  const t = await showBilling(() => {});
  const s = t.screen;
  assert.ok(s.getByRole("heading", { name: "Billing" }));
  assert.ok(s.getByText("Everyone pays on the"));
  assert.ok(s.getByText("A cycle runs from the 26th to the 25th"));
  assert.equal(
    s.getByRole("textbox", { name: "Day of the month everyone pays" }).value,
    "25",
  );
  assert.equal(
    s
      .getByRole("switch", { name: "First payment covers only the days left" })
      .getAttribute("aria-checked"),
    "true",
  );
  assert.ok(s.getByText("Entrepreneurs are paid on the"));
  assert.equal(
    s.getByRole("textbox", { name: "Day of the month entrepreneurs are paid" })
      .value,
    "Last",
  );
  assert.ok(s.getByText("of the month"));
  assert.ok(s.getByText("day of the month"));
});

test("billing: changing the day moves the cycle note, and Save is one patch with one key per change", async () => {
  const { billingWrites } = await import("./BillingSection.tsx");
  const patches = [];
  const t = await showBilling((p) => patches.push(p));
  const s = t.screen;
  t.fireEvent.change(
    s.getByRole("textbox", { name: "Day of the month everyone pays" }),
    {
      target: { value: "22" },
    },
  );
  assert.ok(s.getByText("A cycle runs from the 23rd to the 22nd"));
  t.fireEvent.click(
    s.getByRole("switch", { name: "First payment covers only the days left" }),
  );
  t.fireEvent.change(
    s.getByRole("textbox", { name: "Day of the month entrepreneurs are paid" }),
    { target: { value: "28" } },
  );
  await t.act(async () => {
    t.fireEvent.click(s.getByRole("button", { name: "Save changes" }));
    await flush();
  });
  assert.deepEqual(patches, [
    {
      billing: {
        cycleDay: 22,
        firstPaymentPartMonth: false,
        entrepreneurPayDay: 28,
      },
    },
  ]);
  assert.deepEqual(billingWrites(patches[0].billing), [
    { key: "billing.cycle_day", value: 22 },
    { key: "billing.first_payment_part_month", value: false },
    { key: "payouts.day", value: 28 },
  ]);
});

test("billing: Last is the last day (0), in any case; a day over 28 or a word is refused and nothing is sent", async () => {
  const patches = [];
  const t = await showBilling((p) => patches.push(p), {
    ...BILLING,
    entrepreneurPayDay: 25,
  });
  const s = t.screen;
  const pay = s.getByRole("textbox", {
    name: "Day of the month entrepreneurs are paid",
  });
  t.fireEvent.change(pay, { target: { value: "last" } });
  await t.act(async () => {
    t.fireEvent.click(s.getByRole("button", { name: "Save changes" }));
    await flush();
  });
  assert.deepEqual(patches, [{ billing: { entrepreneurPayDay: 0 } }]);
  t.fireEvent.change(pay, { target: { value: "29" } });
  assert.ok(s.getByText("Write Last, or a day from 1 to 28."));
  const cycle = s.getByRole("textbox", {
    name: "Day of the month everyone pays",
  });
  t.fireEvent.change(cycle, { target: { value: "0" } });
  assert.ok(s.getByText("Use a whole number from 1 to 28."));
  await t.act(async () => {
    t.fireEvent.click(s.getByRole("button", { name: "Save changes" }));
    await flush();
  });
  assert.equal(patches.length, 1, "nothing more is sent");
});
