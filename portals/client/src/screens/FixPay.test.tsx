// client/FixPay behaviour: the facts, the three ways to pay and what each press sends, the warning days that follow the
// settings, a pick that gives way to a new view model, and a button that ignores a second tap. The pixels and copy:
// test:screens (client/FixPay).
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, setupDom } from "../../tests/unit/screen-dom.ts";
import type { FixPayVm } from "./FixPay.vm.ts";

const vm = fixture<FixPayVm>("FixPay");
setupDom();

async function open(props: Record<string, unknown> = {}, v: FixPayVm = vm) {
  const { FixPayScreen } = await import("./FixPay.tsx");
  const view = await draw(FixPayScreen, { vm: v, ...props });
  return {
    ...view,
    show: (next: FixPayVm) => view.show({ vm: next, ...props } as never),
  };
}

const rows = () =>
  [...document.querySelectorAll("dl > div")].map((row) => row.textContent);
const pressed = () =>
  [...document.querySelectorAll("button[aria-pressed]")].map((b) =>
    b.getAttribute("aria-pressed"),
  );

test("fix_payment_facts: plan, to pay now, was due, the three ways and the buttons", async () => {
  const { body } = await open();
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Fix my payment",
  );
  assert.deepEqual(rows(), [
    "PlanWebsite and 3 posts a week",
    "To pay nowR500",
    "Was due25 November",
  ]);
  assert.ok(body.getByText("How do you want to pay?"));
  const card = body.getByRole("button", { name: /Try my card again/ });
  assert.ok(card.textContent?.includes("Card ending 4821"));
  assert.ok(body.getByRole("button", { name: /Use a different card/ }));
  const debit = body.getByRole("button", { name: /Debit order/ });
  assert.ok(debit.textContent?.includes("From your bank account each month"));
  assert.ok(body.getByRole("button", { name: "Pay R500" }));
  assert.ok(body.getByRole("link", { name: "I need more time. Talk to us" }));
});

test("warning_days_follow_the_settings: 14 and 30, then 10 and 21", async () => {
  const { body, show } = await open();
  assert.ok(
    body.getByText(
      "Not paid after 14 days: your website pauses. After 30 days it comes down.",
    ),
  );
  show({ ...vm, pauseDay: 10, takedownDay: 21 });
  assert.ok(
    body.getByText(
      "Not paid after 10 days: your website pauses. After 21 days it comes down.",
    ),
  );
  assert.ok(body.queryByText(/after 14 days/) === null);
});

test("Try my card again is picked first; a press picks another way and reports it", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await open({
    onChooseMethod: (m: string) => seen.push(m),
  });
  assert.deepEqual(pressed(), ["true", "false", "false"]);
  fireEvent.click(body.getByRole("button", { name: /Use a different card/ }));
  assert.deepEqual(pressed(), ["false", "true", "false"]);
  fireEvent.click(body.getByRole("button", { name: /Debit order/ }));
  assert.deepEqual(pressed(), ["false", "false", "true"]);
  assert.deepEqual(seen, ["new_card", "debit_order"]);
});

test("Pay sends the way that is picked, and a debit order only asks us to set it up", async () => {
  const paid: string[] = [];
  const { body, fireEvent } = await open({
    onPay: (m: string) => paid.push(m),
  });
  fireEvent.click(body.getByRole("button", { name: "Pay R500" }));
  fireEvent.click(body.getByRole("button", { name: /Use a different card/ }));
  fireEvent.click(body.getByRole("button", { name: "Pay R500" }));
  fireEvent.click(body.getByRole("button", { name: /Debit order/ }));
  assert.ok(body.queryByRole("button", { name: "Pay R500" }) === null);
  fireEvent.click(body.getByRole("button", { name: "Ask us to set it up" }));
  assert.deepEqual(paid, ["card_again", "new_card", "debit_order"]);
});

test("a new view model wins over an older pick (nothing is seeded once)", async () => {
  const { body, fireEvent, show } = await open();
  fireEvent.click(body.getByRole("button", { name: /Debit order/ }));
  assert.deepEqual(pressed(), ["false", "false", "true"]);
  show({ ...vm, method: "new_card", amountCents: 80000 });
  assert.deepEqual(pressed(), ["false", "true", "false"]);
  assert.ok(body.getByRole("button", { name: "Pay R800" }));
});

test("while paying the button is busy and a second tap does nothing; a declined try says so", async () => {
  let n = 0;
  const { body, fireEvent } = await open(
    { onPay: () => n++ },
    { ...vm, submitting: true, declined: true },
  );
  const button = body.getByRole("button", { name: "Pay R500" });
  assert.equal(button.getAttribute("aria-busy"), "true");
  fireEvent.click(button);
  fireEvent.click(button);
  assert.equal(n, 0);
  assert.ok(
    body.getByRole("alert").textContent?.includes("did not go through"),
  );
});

test("while setting up a debit order the button is busy and a second tap does nothing", async () => {
  const paid: string[] = [];
  const { body, fireEvent } = await open(
    { onPay: (m: string) => paid.push(m) },
    { ...vm, method: "debit_order", submitting: true },
  );
  const button = body.getByRole("button", { name: "Ask us to set it up" });
  assert.equal(button.getAttribute("aria-busy"), "true");
  fireEvent.click(button);
  assert.deepEqual(paid, []);
});

test("the back arrow and Talk to us are links that call their handlers", async () => {
  const seen: string[] = [];
  const stop = (name: string) => (event: { preventDefault(): void }) => {
    seen.push(name);
    event.preventDefault();
  };
  const { body, fireEvent } = await open({
    onBack: stop("back"),
    onTalk: stop("talk"),
  });
  fireEvent.click(body.getByRole("link", { name: "Back" }));
  fireEvent.click(
    body.getByRole("link", { name: "I need more time. Talk to us" }),
  );
  assert.deepEqual(seen, ["back", "talk"]);
});
