// client/BuyDone behaviour: the amount and the stop date come from the view model, the steps move on with `step`, and Back
// to home is a link. The pixels and copy: test:screens (client/BuyDone).
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, setupDom } from "../../tests/unit/screen-dom.ts";
import type { BuyDoneVm } from "./BuyDone.vm.ts";

const vm = fixture<BuyDoneVm>("BuyDone");
setupDom();

async function open(props: Record<string, unknown> = {}, v: BuyDoneVm = vm) {
  const { BuyDoneScreen } = await import("./BuyDone.tsx");
  const view = await draw(BuyDoneScreen, { vm: v, ...props });
  return {
    ...view,
    show: (next: BuyDoneVm) => view.show({ vm: next, ...props } as never),
  };
}

const steps = () => [...document.querySelectorAll("main ol > li")];

test("buy_done_steps: Today, Within 3 working days, Files and logins sent here when it is done, 25 December", async () => {
  const { body } = await open();
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "The website is yours",
  );
  assert.ok(body.getByText("We got your R5,000. Your receipt is in Invoices."));
  const text = steps().map((li) => li.textContent);
  assert.deepEqual(text, [
    "PaidToday",
    "2Website address moved to your nameWithin 3 working days",
    "3Website in your own Cloudflare accountFiles and logins sent here when it is done",
    "4Monthly payments stop25 December",
  ]);
});

test("Paid is ticked, the step in progress is numbered, later ones are open rings", async () => {
  const { body, show } = await open();
  const current = () =>
    document.querySelector('[aria-current="step"]')?.textContent;
  assert.equal(current(), "2");
  assert.equal(body.getAllByRole("img", { name: "Done" }).length, 1);
  show({ ...vm, step: 4 });
  assert.equal(current(), "4");
  assert.equal(body.getAllByRole("img", { name: "Done" }).length, 3);
});

test("step 3 in progress: Paid and step 2 are ticked, step 3 is numbered, step 4 is an open ring", async () => {
  const { body, show } = await open();
  show({ ...vm, step: 3 });
  assert.equal(
    document.querySelector('[aria-current="step"]')?.textContent,
    "3",
  );
  assert.equal(body.getAllByRole("img", { name: "Done" }).length, 2);
});

test("the amount and the stop date follow a new view model", async () => {
  const { body, show } = await open();
  show({ ...vm, paidCents: 650000, monthlyStopsLabel: "25 January" });
  assert.ok(body.getByText("We got your R6,500. Your receipt is in Invoices."));
  assert.ok(steps()[3]?.textContent?.includes("25 January"));
});

test("Back to home is a link to the home screen and calls onHome", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await open({
    onHome: (event: { preventDefault(): void }) => {
      seen.push("home");
      event.preventDefault();
    },
  });
  const home = body.getByRole("link", { name: "Back to home" });
  assert.equal(home.getAttribute("href"), "/home");
  fireEvent.click(home);
  assert.deepEqual(seen, ["home"]);
});
