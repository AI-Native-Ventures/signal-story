// client/AddOns behaviour: the list comes from the view model, the food tag only on a food add-on, Add reports which
// add-on was pressed, and a bought add-on has no Add button (gap G6). The pixels and copy: test:screens (client/AddOns).
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, setupDom } from "../../tests/unit/screen-dom.ts";
import type { AddOnsVm } from "./AddOns.vm.ts";

const vm = fixture<AddOnsVm>("AddOns");
setupDom();

async function open(props: Record<string, unknown> = {}, v: AddOnsVm = vm) {
  const { AddOnsScreen } = await import("./AddOns.tsx");
  const view = await draw(AddOnsScreen, { vm: v, ...props });
  return {
    ...view,
    show: (next: AddOnsVm) => view.show({ vm: next, ...props } as never),
  };
}

// The cards, not the tab bar items: the list inside the main landmark.
const cards = () => [...document.querySelectorAll("main li")];

test("add_on_list: names and prices as drawn, each a month", async () => {
  const { body } = await open();
  const names = [
    "We post for you",
    "Google care",
    "WhatsApp assistant",
    "Menu and WhatsApp orders",
    "A person for support",
  ];
  const prices = [
    "R500 a month",
    "R300 a month",
    "R500 a month",
    "R500 a month",
    "R500 a month",
  ];
  const items = cards();
  assert.equal(items.length, 5);
  items.forEach((li, i) => {
    assert.ok(li.textContent?.includes(names[i] as string), names[i]);
    assert.ok(li.textContent?.includes(prices[i] as string), prices[i]);
  });
  assert.equal(body.getByRole("heading", { level: 1 }).textContent, "Add more");
});

test("only Menu and WhatsApp orders carries the For food businesses tag", async () => {
  await open();
  const tagged = cards().filter((li) =>
    li.textContent?.includes("For food businesses"),
  );
  assert.equal(tagged.length, 1);
  assert.ok(tagged[0]?.textContent?.includes("Menu and WhatsApp orders"));
});

test("Add reports the add-on of its own card, and each button names its card", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await open({
    onAdd: (id: string) => seen.push(id),
  });
  fireEvent.click(body.getByRole("button", { name: "Add Google care" }));
  fireEvent.click(
    body.getByRole("button", { name: "Add A person for support" }),
  );
  assert.deepEqual(seen, ["google", "support"]);
});

test("a bought add-on has no Add button, and a new view model updates the list", async () => {
  const { body, show } = await open();
  assert.equal(body.getAllByRole("button").length, 5);
  assert.equal(cards().length, 5);
  show({
    ...vm,
    addOns: vm.addOns.map((a) =>
      a.id === "google" ? { ...a, bought: true } : a,
    ),
  });
  assert.equal(body.getAllByRole("button").length, 4);
  assert.ok(body.queryByRole("button", { name: "Add Google care" }) === null);
  assert.ok(body.getByText("Google care"));
  show({ ...vm, addOns: vm.addOns.slice(0, 1) });
  assert.equal(cards().length, 1);
});

test("the back arrow links to My plan and calls onBack; the tab bar marks My plan", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await open({
    onBack: (event: { preventDefault(): void }) => {
      seen.push("back");
      event.preventDefault();
    },
  });
  const back = body.getByRole("link", { name: "Back" });
  assert.equal(back.getAttribute("href"), "/billing");
  fireEvent.click(back);
  assert.deepEqual(seen, ["back"]);
  assert.equal(
    body.getByRole("link", { name: "My plan" }).getAttribute("aria-current"),
    "page",
  );
});
