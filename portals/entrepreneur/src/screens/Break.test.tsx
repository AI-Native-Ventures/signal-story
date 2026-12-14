// entrepreneur/Break: picking 2 weeks reports days 14 for the preview and shows the server's own label built
// from lessCents 46667, the button names the return day, and Until I say shows its own line and a plain Pause.
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, installDom } from "../../tests/unit/dom.ts";
import { BreakScreen } from "./Break.tsx";
import type { BreakSend, BreakVm } from "./Break.vm.ts";

installDom();
const vm = fixture<BreakVm>("Break");

test("2 weeks starts picked, its preview label comes from the server's cents, and the button names the return day", async () => {
  const { body } = await draw(BreakScreen, { vm });
  assert.equal(
    body.getByRole("button", { name: "2 weeks" }).getAttribute("aria-pressed"),
    "true",
  );
  assert.ok(body.getByText("2 weeks away"));
  assert.ok(
    body.getByText("About R470 less"),
    "the server's label for lessCents 46667",
  );
  assert.ok(body.getByText("Everything comes back to you on 22 December."));
  assert.ok(
    body.getByRole("button", { name: "Pause my calls until 22 December" }),
  );
  assert.equal(vm.preview?.lessCents, 46667);
});

test("picking a length reports its days for the preview call", async () => {
  const asked: (number | null)[] = [];
  const { body, fireEvent } = await draw(BreakScreen, {
    vm,
    onChoice: (days) => asked.push(days),
  });
  fireEvent.click(body.getByRole("button", { name: "1 week" }));
  fireEvent.click(body.getByRole("button", { name: "2 weeks" }));
  fireEvent.click(body.getByRole("button", { name: "1 month" }));
  assert.deepEqual(asked, [7, 14, 30]);
  assert.equal(
    body.getByRole("button", { name: "1 month" }).getAttribute("aria-pressed"),
    "true",
  );
});

test("a finite length with no preview yet cannot pause: the button will not act", async () => {
  const sent: BreakSend[] = [];
  const { body, fireEvent } = await draw(BreakScreen, {
    vm: { ...vm, preview: null },
    onPause: (b) => sent.push(b),
  });
  const pause = body.getByRole("button", { name: "Pause my calls" });
  assert.equal(pause.getAttribute("aria-disabled"), "true");
  fireEvent.click(pause);
  assert.deepEqual(sent, []);
});

test("Pause posts the length on screen", async () => {
  const sent: BreakSend[] = [];
  const { body, fireEvent } = await draw(BreakScreen, {
    vm,
    onPause: (b) => sent.push(b),
  });
  fireEvent.click(body.getByRole("button", { name: /Pause my calls/ }));
  assert.deepEqual(sent, [{ code: "2weeks", days: 14 }]);
});

test("Until I say shows its line, a plain Pause button, and no return day", async () => {
  const sent: BreakSend[] = [];
  const { body, fireEvent } = await draw(BreakScreen, {
    vm: { ...vm, selected: "untilISay", preview: null },
    onPause: (b) => sent.push(b),
  });
  assert.ok(body.getByText("Every day you are away is not paid"));
  assert.ok(body.getByRole("button", { name: "Pause my calls" }));
  assert.equal(body.queryByText(/comes back/), null);
  assert.equal(body.queryByText("About R470 less"), null);
  fireEvent.click(body.getByRole("button", { name: "Pause my calls" }));
  assert.deepEqual(sent, [{ code: "untilISay", days: null }]);
});
