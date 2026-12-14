// client/Notices behaviour: five switches drawn from the view model, a press reports the switch and its new value, and the
// screen never flips a switch the view model has not changed. The pixels and copy: test:screens (client/Notices).
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, setupDom } from "../../tests/unit/screen-dom.ts";
import type { NoticesVm } from "./Notices.vm.ts";

const vm = fixture<NoticesVm>("Notices");
setupDom();

async function open(props: Record<string, unknown> = {}, v: NoticesVm = vm) {
  const { NoticesScreen } = await import("./Notices.tsx");
  const view = await draw(NoticesScreen, { vm: v, ...props });
  return {
    ...view,
    show: (next: NoticesVm) => view.show({ vm: next, ...props } as never),
  };
}

const states = () =>
  [...document.querySelectorAll('main [role="switch"]')].map(
    (s) => `${s.getAttribute("aria-label")}:${s.getAttribute("aria-checked")}`,
  );

test("notices_switches: New messages, Posts, Payments on, Changes off, Quiet at night on", async () => {
  const { body } = await open();
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "WhatsApp notices",
  );
  assert.deepEqual(states(), [
    "New messages:true",
    "Posts:true",
    "Payments:true",
    "Changes:false",
    "Quiet at night:true",
  ]);
  assert.ok(body.getByText("Nothing between 18:00 and 08:00"));
  assert.ok(body.getByText("Your sign in code always comes on WhatsApp."));
});

test("a press reports the switch and the value it should now have", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await open({
    onToggle: (which: string, on: boolean) => seen.push(`${which} ${on}`),
  });
  fireEvent.click(body.getByRole("switch", { name: "Changes" }));
  fireEvent.click(body.getByRole("switch", { name: "Posts" }));
  fireEvent.click(body.getByRole("switch", { name: "Quiet at night" }));
  assert.deepEqual(seen, ["changes true", "posts false", "quiet false"]);
});

test("the screen draws the view model: a press alone changes nothing, a new view model does", async () => {
  const { body, fireEvent, show } = await open({ onToggle: () => undefined });
  fireEvent.click(body.getByRole("switch", { name: "Changes" }));
  assert.equal(states()[3], "Changes:false");
  show({ ...vm, on: { ...vm.on, changes: true, messages: false } });
  assert.equal(states()[0], "New messages:false");
  assert.equal(states()[3], "Changes:true");
});

test("the quiet hours come from the view model", async () => {
  const { body, show } = await open();
  show({ ...vm, quietFrom: "20:00", quietTo: "06:30" });
  assert.ok(body.getByText("Nothing between 20:00 and 06:30"));
  assert.ok(body.queryByText("Nothing between 18:00 and 08:00") === null);
});
