// client/Buy behaviour: the price and the two stop dates come from the view model, Pay reports once and ignores a second
// tap, and the way back is a link. The pixels and copy: test:screens (client/Buy).
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, setupDom } from "../../tests/unit/screen-dom.ts";
import type { BuyVm } from "./Buy.vm.ts";

const vm = fixture<BuyVm>("Buy");
setupDom();

async function open(props: Record<string, unknown> = {}, v: BuyVm = vm) {
  const { BuyScreen } = await import("./Buy.tsx");
  const view = await draw(BuyScreen, { vm: v, ...props });
  return {
    ...view,
    show: (next: BuyVm) => view.show({ vm: next, ...props } as never),
  };
}

const rows = () =>
  [...document.querySelectorAll("dl > div")].map((row) => row.textContent);

test("buy: the price, both stop dates, the three promises and the secure line", async () => {
  const { body } = await open();
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Buy my website",
  );
  assert.deepEqual(rows(), [
    "Once offR5,000",
    "Monthly payments stop25 December",
    "Posts and changes stop25 December",
  ]);
  const promises = body.getAllByRole("listitem").map((li) => li.textContent);
  assert.deepEqual(promises, [
    "We move the website address into your name.",
    "We move the website to your own free Cloudflare account.",
    "We send you the files and logins.",
  ]);
  assert.ok(body.getByRole("button", { name: "Pay R5,000" }));
  assert.ok(body.getByText("Secure payment by PayFast."));
});

test("the price and the dates follow a new view model", async () => {
  const { body, show } = await open();
  show({
    ...vm,
    priceCents: 650000,
    monthlyStopsLabel: "25 January",
    postsStopLabel: "1 February",
  });
  assert.deepEqual(rows(), [
    "Once offR6,500",
    "Monthly payments stop25 January",
    "Posts and changes stop1 February",
  ]);
  assert.ok(body.getByRole("button", { name: "Pay R6,500" }));
});

test("Pay calls onPay once per tap and does nothing while paying", async () => {
  let n = 0;
  const first = await open({ onPay: () => n++ });
  first.fireEvent.click(first.body.getByRole("button", { name: "Pay R5,000" }));
  assert.equal(n, 1);
  first.unmount();
  const busy = await open({ onPay: () => n++ }, { ...vm, submitting: true });
  const button = busy.body.getByRole("button", { name: "Pay R5,000" });
  assert.equal(button.getAttribute("aria-busy"), "true");
  busy.fireEvent.click(button);
  busy.fireEvent.click(button);
  assert.equal(n, 1);
});

test("the back arrow links to the choices and calls onBack", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await open({
    onBack: (event: { preventDefault(): void }) => {
      seen.push("back");
      event.preventDefault();
    },
  });
  const back = body.getByRole("link", { name: "Back" });
  assert.equal(back.getAttribute("href"), "/cancel");
  fireEvent.click(back);
  assert.deepEqual(seen, ["back"]);
});
