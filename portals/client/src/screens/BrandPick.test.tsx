// client/BrandPick behaviour: three ideas, one picked at a time, the label and the button follow the pick, a new view model
// wins over an older pick. The pixels and copy: test:screens (client/BrandPick).
import assert from "node:assert/strict";
import { test } from "node:test";
import { draw, fixture, setupDom } from "../../tests/unit/screen-dom.ts";
import type { BrandPickVm } from "./BrandPick.vm.ts";

const vm = fixture<BrandPickVm>("BrandPick");
setupDom();

async function open(props: Record<string, unknown> = {}, v: BrandPickVm = vm) {
  const { BrandPickScreen } = await import("./BrandPick.tsx");
  const view = await draw(BrandPickScreen, { vm: v, ...props });
  return {
    ...view,
    show: (next: BrandPickVm) => view.show({ vm: next, ...props } as never),
  };
}

const pressed = () =>
  [...document.querySelectorAll("button[aria-pressed]")].map((b) =>
    b.getAttribute("aria-pressed"),
  );
const labels = () =>
  [...document.querySelectorAll("button[aria-pressed]")].map(
    (b) => b.textContent,
  );

test("brand_pick: Option A (your pick), Option B, Option C, and the two buttons", async () => {
  const { body } = await open();
  assert.equal(
    body.getByRole("heading", { level: 1 }).textContent,
    "Pick your new logo",
  );
  assert.ok(
    body.getByText(
      "Three ideas made for Kasi Coals. Pick one, or ask for changes.",
    ),
  );
  assert.deepEqual(labels(), [
    "KASI COALSSHISA NYAMAOption A, your pick",
    "KASI COALSTEMBISAOption B",
    "KASI COALSBUTCHERY AND BRAAIOption C",
  ]);
  assert.deepEqual(pressed(), ["true", "false", "false"]);
  assert.ok(body.getByRole("button", { name: "Use option A" }));
  assert.ok(body.getByRole("link", { name: "Ask for changes" }));
});

test("a press picks that idea, moves the label and the button, and reports it", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await open({
    onPick: (id: string) => seen.push(`pick ${id}`),
    onUse: (id: string) => seen.push(`use ${id}`),
  });
  fireEvent.click(body.getByRole("button", { name: /Option C/ }));
  assert.deepEqual(pressed(), ["false", "false", "true"]);
  assert.equal(labels()[2], "KASI COALSBUTCHERY AND BRAAIOption C, your pick");
  assert.equal(labels()[0], "KASI COALSSHISA NYAMAOption A");
  fireEvent.click(body.getByRole("button", { name: "Use option C" }));
  assert.deepEqual(seen, ["pick c", "use c"]);
});

test("a new view model wins over an older pick", async () => {
  const { body, fireEvent, show } = await open();
  fireEvent.click(body.getByRole("button", { name: /Option B/ }));
  assert.deepEqual(pressed(), ["false", "true", "false"]);
  show({ ...vm, pick: "c" });
  assert.deepEqual(pressed(), ["false", "false", "true"]);
  assert.ok(body.getByRole("button", { name: "Use option C" }));
});

test("Ask for changes is a link that calls onChanges, and the back arrow returns to the brand page", async () => {
  const seen: string[] = [];
  const { body, fireEvent } = await open({
    onChanges: (event: { preventDefault(): void }) => {
      seen.push("changes");
      event.preventDefault();
    },
    onBack: (event: { preventDefault(): void }) => {
      seen.push("back");
      event.preventDefault();
    },
  });
  fireEvent.click(body.getByRole("link", { name: "Ask for changes" }));
  fireEvent.click(body.getByRole("link", { name: "Back" }));
  assert.deepEqual(seen, ["changes", "back"]);
  assert.equal(
    body.getByRole("link", { name: "Back" }).getAttribute("href"),
    "/brand",
  );
});
