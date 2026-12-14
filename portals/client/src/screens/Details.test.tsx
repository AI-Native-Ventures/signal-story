// client/Details behaviour: the six rows come from the view model, Edit names its topic (gap G5), the menu row is only
// drawn for a business with a menu, and nothing is edited on the screen. The pixels and copy: test:screens (client/Details).
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, setupDom } from "../../tests/unit/screen-dom.ts";
import type { DetailsVm } from "./Details.vm.ts";

const vm = fixture<DetailsVm>("Details");
setupDom();

async function open(props: Record<string, unknown> = {}, v: DetailsVm = vm) {
  const { DetailsScreen } = await import("./Details.tsx");
  const view = await draw(DetailsScreen, { vm: v, ...props });
  return {
    ...view,
    show: (next: DetailsVm) => view.show({ vm: next, ...props } as never),
  };
}

const rows = () =>
  [...document.querySelectorAll("main ul li")].map((li) => li.textContent);

test("details_rows: Business name, Hours, Address, Phone and WhatsApp, Menu and prices, About us", async () => {
  const { body } = await open();
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "My business details",
  );
  assert.deepEqual(rows(), [
    "Business nameKasi CoalsEdit Business name",
    "HoursThursday to Sunday, from 11:00Edit Hours",
    "AddressTembisa, GautengEdit Address",
    "Phone and WhatsApp082 555 0142Edit Phone and WhatsApp",
    "Menu and prices14 itemsEdit Menu and prices",
    "About usPick your meat, we braai itEdit About us",
  ]);
});

test("Edit sends a change request with the topic of its own row", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await open({
    onEdit: (topic: string) => seen.push(topic),
  });
  fireEvent.click(body.getByRole("button", { name: "Edit Hours" }));
  fireEvent.click(body.getByRole("button", { name: "Edit Menu and prices" }));
  fireEvent.click(body.getByRole("button", { name: "Edit About us" }));
  fireEvent.click(
    body.getByRole("button", { name: "Edit Phone and WhatsApp" }),
  );
  assert.deepEqual(seen, ["hours", "menu", "about", "phone"]);
});

test("a business with no menu has no Menu row, and one item reads as one item", async () => {
  const { menuItems: _none, ...noMenu } = vm;
  const { body, show } = await open({}, noMenu);
  assert.equal(rows().length, 5);
  assert.ok(body.queryByText("Menu and prices") === null);
  show({ ...vm, menuItems: 1 });
  assert.ok(body.getByText("1 item"));
  show({ ...vm, menuItems: 22 });
  assert.ok(body.getByText("22 items"));
});

test("the values follow a new view model", async () => {
  const { body, show } = await open();
  show({ ...vm, hours: "Every day, from 09:00", address: "Soweto, Gauteng" });
  assert.ok(body.getByText("Every day, from 09:00"));
  assert.ok(body.getByText("Soweto, Gauteng"));
  assert.ok(body.queryByText("Tembisa, Gauteng") === null);
});

test("the screen holds no field: details are never edited in place", async () => {
  await open();
  assert.equal(
    document.querySelectorAll("input, textarea, [contenteditable]").length,
    0,
  );
});
