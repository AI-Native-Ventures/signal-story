// client/People behaviour: the owner sees the list and both actions, a helper sees the list and nothing to press (gap G6),
// the actions report, and the list follows the view model. The pixels and copy: test:screens (client/People).
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, setupDom } from "../../tests/unit/screen-dom.ts";
import type { PeopleVm } from "./People.vm.ts";

const vm = fixture<PeopleVm>("People");
setupDom();

async function open(props: Record<string, unknown> = {}, v: PeopleVm = vm) {
  const { PeopleScreen } = await import("./People.tsx");
  const view = await draw(PeopleScreen, { vm: v, ...props });
  return {
    ...view,
    show: (next: PeopleVm) => view.show({ vm: next, ...props } as never),
  };
}

const people = () =>
  [...document.querySelectorAll("main ul li")].map((li) => li.textContent);

test("people_list: Thabo M. owner, Zanele M. helper with her note, then both actions", async () => {
  const { body } = await open();
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Who can sign in",
  );
  assert.deepEqual(people(), [
    "TMThabo M.082 555 0142Owner",
    "ZMZanele M.071 555 0188. Posts and photos only.Helper",
  ]);
  assert.ok(body.getByRole("button", { name: /Add a person/ }));
  assert.ok(body.getByRole("button", { name: /Change my number/ }));
  assert.ok(body.getByText("They sign in with their own number"));
  assert.ok(body.getByText("We send a code to the new one"));
});

test("the actions report a press", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await open({
    onAdd: () => seen.push("add"),
    onChangeNumber: () => seen.push("change"),
  });
  fireEvent.click(body.getByRole("button", { name: /Add a person/ }));
  fireEvent.click(body.getByRole("button", { name: /Change my number/ }));
  assert.deepEqual(seen, ["add", "change"]);
});

test("a helper sees the list and nothing to press", async () => {
  const { body } = await open({}, { ...vm, viewer: "helper" });
  assert.equal(people().length, 2);
  assert.ok(body.queryByText("Add a person") === null);
  assert.ok(body.queryByText("Change my number") === null);
  assert.equal(document.querySelectorAll("main button").length, 0);
});

test("a viewer who becomes a helper loses the actions, and the list follows the view model", async () => {
  const { body, show } = await open();
  assert.ok(body.getByText("Add a person"));
  show({
    ...vm,
    viewer: "helper",
    people: [
      {
        id: "a",
        name: "Lindiwe K.",
        initials: "LK",
        phone: "083 555 0101",
        role: "owner",
      },
    ],
  });
  assert.ok(body.queryByText("Add a person") === null);
  assert.deepEqual(people(), ["LKLindiwe K.083 555 0101Owner"]);
});
