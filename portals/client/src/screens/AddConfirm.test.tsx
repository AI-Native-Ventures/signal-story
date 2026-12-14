// client/AddConfirm behaviour: the amounts come ready-made from the view model, the button names today's payment, a second
// tap while paying does nothing, and the upgrade reuses the screen with its own copy (gap G3). The pixels and copy:
// test:screens (client/AddConfirm).
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, setupDom } from "../../tests/unit/screen-dom.ts";
import type { AddConfirmVm } from "./AddConfirm.vm.ts";

const vm = fixture<AddConfirmVm>("AddConfirm");
setupDom();

async function open(props: Record<string, unknown> = {}, v: AddConfirmVm = vm) {
  const { AddConfirmScreen } = await import("./AddConfirm.tsx");
  const view = await draw(AddConfirmScreen, { vm: v, ...props });
  return {
    ...view,
    show: (next: AddConfirmVm) => view.show({ vm: next, ...props } as never),
  };
}

const rows = () =>
  [...document.querySelectorAll("dl > div")].map((row) => row.textContent);

test("add_confirm: today, from, new monthly payment and card as drawn", async () => {
  const { body } = await open();
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Add a person for support",
  );
  assert.ok(
    body.getByText("Your own person at Signal Story to message or call."),
  );
  assert.deepEqual(rows(), [
    "Today, for 8 to 25 DecemberR300",
    "From 25 DecemberR500 a month more",
    "Your new monthly paymentR1,000",
    "Paying withCard ending 4821",
  ]);
  assert.ok(body.getByRole("button", { name: "Add and pay R300" }));
  assert.ok(body.getByRole("link", { name: "Not now" }));
});

test("Add and pay calls onConfirm once per tap", async () => {
  let n = 0;
  const { body, fireEvent } = await open({ onConfirm: () => n++ });
  fireEvent.click(body.getByRole("button", { name: "Add and pay R300" }));
  assert.equal(n, 1);
});

test("while paying the button is busy and a second tap does nothing", async () => {
  let n = 0;
  const { body, fireEvent } = await open(
    { onConfirm: () => n++ },
    { ...vm, submitting: true },
  );
  const button = body.getByRole("button", { name: "Add and pay R300" });
  assert.equal(button.getAttribute("aria-busy"), "true");
  fireEvent.click(button);
  fireEvent.click(button);
  assert.equal(n, 0);
});

test("the amounts follow a new view model (R350 today, R483.33 style cents)", async () => {
  const { body, show } = await open();
  show({
    ...vm,
    todayCents: 48333,
    extraMonthlyCents: 150000,
    newMonthlyCents: 200000,
  });
  assert.ok(body.getByRole("button", { name: "Add and pay R483.33" }));
  assert.deepEqual(rows().slice(0, 3), [
    "Today, for 8 to 25 DecemberR483.33",
    "From 25 DecemberR1,500 a month more",
    "Your new monthly paymentR2,000",
  ]);
});

test("the upgrade reuses the screen with its own words", async () => {
  const { body } = await open(
    {},
    { ...vm, addOn: "upgrade", todayCents: 100000 },
  );
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Move to daily posts and a rebrand",
  );
  assert.ok(body.getByRole("button", { name: "Upgrade and pay R1,000" }));
  assert.ok(body.queryByText("Add a person for support") === null);
});

test("the back arrow and Not now are links to the add-ons and call onBack", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await open({
    onBack: (event: { preventDefault(): void }) => {
      seen.push("back");
      event.preventDefault();
    },
  });
  assert.equal(
    body.getByRole("link", { name: "Back" }).getAttribute("href"),
    "/add-ons",
  );
  assert.equal(
    body.getByRole("link", { name: "Not now" }).getAttribute("href"),
    "/add-ons",
  );
  fireEvent.click(body.getByRole("link", { name: "Back" }));
  fireEvent.click(body.getByRole("link", { name: "Not now" }));
  assert.deepEqual(seen, ["back", "back"]);
});
