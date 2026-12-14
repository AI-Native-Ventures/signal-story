// client/Connect behaviour: the three steps in order, the step the owner is on follows the view model, and the two actions
// report. The pixels and copy: test:screens (client/Connect).
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, setupDom } from "../../tests/unit/screen-dom.ts";
import type { ConnectVm } from "./Connect.vm.ts";

const vm = fixture<ConnectVm>("Connect");
setupDom();

async function open(props: Record<string, unknown> = {}, v: ConnectVm = vm) {
  const { ConnectScreen } = await import("./Connect.tsx");
  const view = await draw(ConnectScreen, { vm: v, ...props });
  return {
    ...view,
    show: (next: ConnectVm) => view.show({ vm: next, ...props } as never),
  };
}

test("connect_steps: the three steps in order", async () => {
  const { body } = await open();
  const steps = body.getAllByRole("listitem").map((li) => li.textContent);
  assert.equal(steps.length, 3);
  assert.ok(steps[0]?.includes("Open your Facebook page"));
  assert.ok(steps[1]?.includes("Give Signal Story access"));
  assert.ok(steps[2]?.includes("Tell us it is done"));
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Let us post for you",
  );
});

test("the step the owner is on is marked, earlier ones are done, and it follows the view model", async () => {
  const { body, show } = await open();
  const current = () =>
    document.querySelector('[aria-current="step"]')?.textContent;
  assert.equal(current(), "1");
  assert.equal(body.queryAllByRole("img", { name: "Done" }).length, 0);
  show({ ...vm, step: 3 });
  assert.equal(current(), "3");
  assert.equal(body.getAllByRole("img", { name: "Done" }).length, 2);
});

test("step 2 in progress: step 1 is ticked, step 2 is numbered, step 3 is an open ring", async () => {
  const { body, show } = await open();
  show({ ...vm, step: 2 });
  assert.equal(
    document.querySelector('[aria-current="step"]')?.textContent,
    "2",
  );
  assert.equal(body.getAllByRole("img", { name: "Done" }).length, 1);
});

test("Show me how calls onShowHow; Stuck? Talk to us is a link that calls onTalk; the arrow goes back", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await open({
    onShowHow: () => seen.push("how"),
    onTalk: (event: { preventDefault(): void }) => {
      seen.push("talk");
      event.preventDefault();
    },
    onBack: (event: { preventDefault(): void }) => {
      seen.push("back");
      event.preventDefault();
    },
  });
  fireEvent.click(body.getByRole("button", { name: "Show me how" }));
  fireEvent.click(body.getByRole("link", { name: "Stuck? Talk to us" }));
  fireEvent.click(body.getByRole("link", { name: "Back" }));
  assert.deepEqual(seen, ["how", "talk", "back"]);
  assert.equal(
    body.getByRole("link", { name: "Back" }).getAttribute("href"),
    "/add-ons",
  );
});
