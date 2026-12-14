// client/Billing behaviour: the facts and the invoice line come from the view model, the upgrade card is gone on the top
// plan, every link and button reports what was pressed, and a new view model changes the screen. The pixels and the exact
// copy are checked by `pnpm -C portals/client test:screens` (client/Billing).
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, setupDom } from "../../tests/unit/screen-dom.ts";
import type { BillingVm } from "./Billing.vm.ts";

const vm = fixture<BillingVm>("Billing");
setupDom();

async function open(props: Record<string, unknown> = {}, v: BillingVm = vm) {
  const { BillingScreen } = await import("./Billing.tsx");
  const view = await draw(BillingScreen, { vm: v, ...props });
  // `show` hands the same screen a new view model, as the app does when the data changes.
  return {
    ...view,
    show: (next: BillingVm) => view.show({ vm: next, ...props } as never),
  };
}

test("billing_facts: plan, price, next payment and card as drawn", async () => {
  const { body } = await open();
  assert.equal(body.getByRole("heading", { level: 1 }).textContent, "My plan");
  const facts = [...document.querySelectorAll("dl > div")].map(
    (row) => row.textContent,
  );
  assert.deepEqual(facts, [
    "PlanWebsite and 3 posts a week",
    "You payR500 a month",
    "Next payment25 December",
    "Paying withCard ending 4821",
  ]);
});

test("the upgrade card says Daily posts and a rebrand, Move to R1,500 a month, Upgrade", async () => {
  const { body } = await open();
  assert.ok(body.getByText("Daily posts and a rebrand"));
  assert.ok(body.getByText("Move to R1,500 a month"));
  assert.ok(body.getByRole("button", { name: "Upgrade" }));
});

test("the upgrade card is absent on the R1,500 plan", async () => {
  const { upgradeMonthlyCents: _gone, ...top } = vm;
  const { body } = await open({}, { ...top, monthlyCents: 150000 });
  assert.ok(body.queryByText("Daily posts and a rebrand") === null);
  assert.ok(body.queryByRole("button", { name: "Upgrade" }) === null);
  assert.ok(body.getByText("R1,500 a month"));
});

test("the invoice line reads 25 November: R500 paid, and follows a new view model", async () => {
  const { body, show } = await open();
  assert.ok(body.getByText("25 November: R500 paid"));
  assert.ok(body.getByRole("link", { name: "See all" }));
  show({
    ...vm,
    lastInvoice: { dateLabel: "25 December", amountCents: 80000, paid: false },
  });
  assert.ok(body.getByText("25 December: R800 not paid"));
  assert.ok(body.queryByText("25 November: R500 paid") === null);
  show({ ...vm, lastInvoice: undefined });
  assert.ok(body.getByText("No invoices yet"));
});

test("Upgrade and Change call their handlers once each", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await open({
    onUpgrade: () => seen.push("upgrade"),
    onChangeCard: () => seen.push("card"),
  });
  fireEvent.click(body.getByRole("button", { name: "Upgrade" }));
  fireEvent.click(body.getByRole("button", { name: "Change" }));
  assert.deepEqual(seen, ["upgrade", "card"]);
});

test("the links go to their pages and call onNavigate with the target on a plain click", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await open({
    onNavigate: (target: string, event: { preventDefault(): void }) => {
      seen.push(target);
      event.preventDefault();
    },
  });
  const links: [string, string, string][] = [
    ["See", "/add-ons", "add-ons"],
    ["See all", "/payments", "payments"],
    ["Open", "/account", "account"],
    ["Cancel my plan", "/cancel", "cancel"],
  ];
  for (const [name, href, target] of links) {
    const link = body.getByRole("link", { name });
    assert.equal(link.getAttribute("href"), href, name);
    fireEvent.click(link);
    assert.equal(seen.at(-1), target, name);
  }
  assert.equal(seen.length, 4);
});

test("a Cmd click on a link is left to the browser (onNavigate is not called)", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await open({
    onNavigate: (target: string) => seen.push(target),
  });
  fireEvent.click(body.getByRole("link", { name: "Cancel my plan" }), {
    metaKey: true,
  });
  assert.deepEqual(seen, []);
});

test("the tab bar marks My plan as the open page and reports a tab click", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await open({
    onTab: (tab: string, event: { preventDefault(): void }) => {
      seen.push(tab);
      event.preventDefault();
    },
  });
  assert.equal(
    body.getByRole("link", { name: "My plan" }).getAttribute("aria-current"),
    "page",
  );
  fireEvent.click(body.getByRole("link", { name: "Posts" }));
  assert.deepEqual(seen, ["posts"]);
});
